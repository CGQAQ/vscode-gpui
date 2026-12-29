//! Find and replace inside an editor. The widget belongs to a group of editors,
//! so it stays open with its text while the group shows another file. The box
//! of the component finds plain text only and has no settings.
use super::{
    search::history::{Field, History},
    view::find_widget,
    *,
};
use crate::workbench::locale::Hint;
use document::{Ranges, Tracked};
use gpui::{
    App, EntityId, FocusHandle, Global, OperatingSystem, Subscription, WeakEntity, px, rgba,
};
use gpui_kit::component::input::{
    InputEditsEvent, OverviewRulerDecoration, Rope, RopeExt, TextareaState,
};
use matches::{MOST, Matcher, Steps};
pub(super) use owner::{Finders, Numbers, SLOW};
use serde::{Deserialize, Serialize};
use std::{
    borrow::Cow,
    cell::{Cell, RefCell},
    collections::HashMap,
    ops::Range,
    rc::Rc,
};
use template::Template;

pub(super) mod matches;
mod owner;
pub(super) mod panel;
mod shared;
pub(super) mod template;

pub(crate) const FIND: &str = "actions.find";
pub(crate) const REPLACE: &str = "editor.action.startFindReplaceAction";
pub(super) const WITH_ARGS: &str = "editor.actions.findWithArgs";
pub(super) const WITH_SELECTION: &str = "actions.findWithSelection";
pub(super) const NEXT: &str = "editor.action.nextMatchFindAction";
pub(super) const PREVIOUS: &str = "editor.action.previousMatchFindAction";
pub(super) const NEXT_SELECTION: &str = "editor.action.nextSelectionMatchFindAction";
pub(super) const PREVIOUS_SELECTION: &str = "editor.action.previousSelectionMatchFindAction";
pub(super) const GO_TO: &str = "editor.action.goToMatchFindAction";
pub(super) const CLOSE: &str = "closeFindWidget";
pub(super) const CASE: &str = "toggleFindCaseSensitive";
pub(super) const WORD: &str = "toggleFindWholeWord";
pub(super) const REGEX: &str = "toggleFindRegex";
pub(super) const KEEP_CASE: &str = "togglePreserveCase";
pub(super) const SCOPE: &str = "toggleFindInSelection";
pub(super) const REPLACE_ONE: &str = "editor.action.replaceOne";
pub(super) const REPLACE_ALL: &str = "editor.action.replaceAll";
pub(super) const SELECT_ALL: &str = "editor.action.selectAllMatches";
/// The button before the fields, which has no command.
pub(super) const UNFOLD: &str = "find-replace";

/// Where Tab goes. The empty places are the fields for the text and for what
/// replaces it.
const STOPS: [&str; 13] = [
    UNFOLD,
    "",
    "",
    CASE,
    WORD,
    REGEX,
    KEEP_CASE,
    PREVIOUS,
    NEXT,
    SCOPE,
    CLOSE,
    REPLACE_ONE,
    REPLACE_ALL,
];

/// How long to wait before the text is searched again after an edit.
const PAUSE: Duration = Duration::from_millis(100);
/// How long a text stays before the history has it.
const SETTLED: Duration = Duration::from_millis(500);
/// How long the box with the options shows while the widget is closed.
const FLASH: Duration = Duration::from_secs(2);
/// A longer selection is not a text to look for.
const LONGEST: usize = 524_288;

pub(super) fn handles(id: &str) -> bool {
    has_title(id) || is_local(id)
}

fn has_title(id: &str) -> bool {
    matches!(id, FIND | REPLACE | WITH_ARGS | WITH_SELECTION | NEXT)
        || matches!(id, PREVIOUS | NEXT_SELECTION | PREVIOUS_SELECTION | GO_TO)
}

/// Commands for the keys in an editor. The command list leaves them out.
pub(super) fn is_local(id: &str) -> bool {
    matches!(id, CLOSE | CASE | WORD | REGEX | KEEP_CASE | SCOPE)
        || matches!(id, REPLACE_ONE | REPLACE_ALL | SELECT_ALL)
}

/// Commands that do nothing while the widget is closed.
pub(super) fn needs_widget(id: &str) -> bool {
    matches!(id, CLOSE | REPLACE_ONE | REPLACE_ALL | SELECT_ALL)
}

/// The keys in an editor and in the widget. Those that need the widget do
/// nothing without it, so the keys keep what else they mean.
pub(crate) fn keys(os: OperatingSystem) -> impl Iterator<Item = (&'static str, &'static str)> {
    let mac = os == OperatingSystem::Mac;
    let key = move |id, on_mac, other| (id, if mac { on_mac } else { other });
    [
        key(FIND, "cmd-f", "ctrl-f"),
        key(REPLACE, "cmd-alt-f", "ctrl-h"),
        key(NEXT, "f3", "f3"),
        key(PREVIOUS, "shift-f3", "shift-f3"),
        key(NEXT_SELECTION, "cmd-f3", "ctrl-f3"),
        key(PREVIOUS_SELECTION, "cmd-shift-f3", "ctrl-shift-f3"),
        key(CASE, "cmd-alt-c", "alt-c"),
        key(WORD, "cmd-alt-w", "alt-w"),
        key(REGEX, "cmd-alt-r", "alt-r"),
        key(SCOPE, "cmd-alt-l", "alt-l"),
        key(KEEP_CASE, "cmd-alt-p", "alt-p"),
        key(REPLACE_ONE, "cmd-shift-1", "ctrl-shift-1"),
        key(REPLACE_ALL, "cmd-alt-enter", "ctrl-alt-enter"),
        key(SELECT_ALL, "alt-enter", "alt-enter"),
        key(CLOSE, "shift-escape", "shift-escape"),
        key(CLOSE, "escape", "escape"),
    ]
    .into_iter()
    .chain(
        [
            (NEXT, "cmd-g"),
            (PREVIOUS, "cmd-shift-g"),
            (WITH_SELECTION, "cmd-e"),
        ]
        .into_iter()
        .filter(move |_| mac),
    )
}

/// The keys of the two boxes, which send them to these commands.
pub(super) const FIND_BOX: [(&str, &str); 2] = [(NEXT, "enter"), (PREVIOUS, "shift-enter")];

pub(super) fn replace_box(
    os: OperatingSystem,
) -> impl Iterator<Item = (&'static str, &'static str)> {
    let all = (os == OperatingSystem::Mac).then_some((REPLACE_ALL, "cmd-enter"));
    [(REPLACE_ONE, "enter")].into_iter().chain(all)
}

/// Where those keys apply. The inputs are the deepest context, so that the
/// keys of the component do not come first.
pub(crate) const CONTEXTS: [&str; 5] = [
    "CodeTextEditor > Input",
    "MergeSide > Input",
    "EditorFind > Input",
    // One of its buttons has the keyboard.
    "EditorFind",
    "OutputText > Input",
];

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Seed {
    Never,
    /// Only what is selected.
    Selection,
    /// Or else the word at the cursor.
    #[default]
    Always,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Scoped {
    #[default]
    Never,
    Always,
    /// If the selection has several lines.
    Multiline,
}

/// What the settings say about a file.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Rules {
    seed: Seed,
    scoped: Scoped,
    moves: bool,
    types: bool,
    space: bool,
    loops: bool,
    closes: bool,
    /// Apps on macOS can search for the same text.
    shares: bool,
    separators: String,
    /// What is empty above the text anyway.
    top: f32,
    line: f32,
    /// The number of cursors that an editor can have.
    most: usize,
}

impl Rules {
    pub fn separators(&self) -> &str {
        &self.separators
    }

    /// What an editor suggests to look for.
    pub fn suggestion(&self, editor: &Entity<EditorState>, cx: &App) -> Option<String> {
        match self.seed {
            Seed::Never => None,
            seed => selected_text(editor, false, seed == Seed::Always, cx),
        }
    }

    pub fn read(
        settings: &settings::Settings,
        path: Option<&Path>,
        language: &str,
        line: f32,
    ) -> Self {
        let get = |name: &str| settings.at(path, &format!("editor.find.{name}"), language);
        let is_on = |name| get(name) != false;
        let seed = match get("seedSearchStringFromSelection") {
            Value::Bool(false) => Seed::Never,
            value if value == "never" => Seed::Never,
            value if value == "selection" => Seed::Selection,
            _ => Seed::Always,
        };
        let scoped = match get("autoFindInSelection") {
            Value::Bool(true) => Scoped::Always,
            value if value == "always" => Scoped::Always,
            value if value == "multiline" => Scoped::Multiline,
            _ => Scoped::Never,
        };
        let separators = settings.at(path, "editor.wordSeparators", language);
        Self {
            seed,
            scoped,
            moves: is_on("cursorMoveOnType"),
            types: is_on("findOnType"),
            space: is_on("addExtraSpaceOnTop"),
            loops: is_on("loop"),
            closes: get("closeOnResult") == true,
            shares: get("globalFindClipboard") == true,
            separators: (separators.as_str())
                .unwrap_or(cursor_motion::words::DEFAULT_SEPARATORS)
                .to_owned(),
            top: settings.space(path, language).top,
            line,
            most: settings.most_cursors(path, language),
        }
    }
}

/// What every widget of a window starts with. The session keeps it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Memory {
    options: matches::Options,
    #[serde(skip_serializing_if = "History::is_empty")]
    history: History,
}

/// The widgets by the editor they search, for what draws the editors.
#[derive(Default)]
struct Registry {
    finders: HashMap<EntityId, WeakEntity<Finder>>,
    /// An editor cannot give these back, so they are used again.
    rulers: HashMap<EntityId, (WeakEntity<EditorState>, ruler::Ruler)>,
    memory: Rc<RefCell<Memory>>,
}
impl Global for Registry {}

/// Earlier texts. Editors and notebooks share them.
pub(super) fn with_history<T>(cx: &mut App, change: impl FnOnce(&mut History) -> T) -> T {
    let memory = &cx.default_global::<Registry>().memory;
    change(&mut memory.borrow_mut().history)
}

pub(super) fn of(editor: EntityId, cx: &App) -> Option<Entity<Finder>> {
    let registry = cx.try_global::<Registry>()?;
    registry.finders.get(&editor)?.upgrade()
}

/// Whether the commands for the same text ask for the same letters.
pub(super) fn matches_case(editor: &Entity<EditorState>, cx: &App) -> bool {
    if let Some(finder) = of(editor.entity_id(), cx) {
        return finder.read(cx).options.case;
    }
    let registry = cx.try_global::<Registry>();
    !editor.read(cx).search_session().case_insensitive
        || registry.is_some_and(|registry| registry.memory.borrow().options.case)
}

/// The characters around words if those commands take only whole words.
pub(super) fn whole(editor: &Entity<EditorState>, cx: &App) -> Option<Rc<str>> {
    if let Some(finder) = of(editor.entity_id(), cx) {
        let finder = finder.read(cx);
        return finder
            .options
            .word
            .then(|| finder.rules.separators().into());
    }
    let registry = cx.try_global::<Registry>()?;
    let is_on = registry.memory.borrow().options.word;
    is_on.then(|| cursor_motion::words::DEFAULT_SEPARATORS.into())
}

/// An edit that the owner of the editor has to make.
pub(super) struct Edit {
    pub edits: Tracked,
    pub text: String,
    pub ranges: Ranges,
    /// After one replacement the search goes on from here.
    pub from: Option<usize>,
}

pub(super) enum Outcome {
    Done,
    /// The key or the command means something else here.
    Other,
    Edit(Edit),
    /// Select these, the first of them with the main cursor. The settings can
    /// allow fewer than there are.
    Select(Ranges, Option<usize>),
    /// Ask for the number of a match.
    Ask,
    /// The expression takes too long to find everything.
    Slow,
}

struct Start {
    /// Show the second row too.
    replaces: bool,
    seed: Option<String>,
    focus: Option<Field>,
}

pub(super) struct Finder {
    pub editor: Entity<EditorState>,
    pub query: Entity<TextareaState>,
    pub replacement: Entity<TextareaState>,
    pub options: matches::Options,
    pub visible: bool,
    pub replacing: bool,
    /// Shows the options for a moment while the widget is closed.
    pub flash: Option<Task<()>>,
    /// The space for the widget, and what the minimap takes of it.
    pub room: (f32, f32),
    pub art: Vec<Vec<u8>>,
    /// The buttons for the keyboard, in the order of Tab.
    stops: [FocusHandle; STOPS.len()],
    /// The last one of them that can be pressed.
    last: Cell<usize>,
    /// The regular expression is not valid.
    pub invalid: bool,
    /// The first line moves down for the widget, but the text stays.
    pub keeps_place: bool,
    rules: Rules,
    memory: Rc<RefCell<Memory>>,
    /// The text that was searched for. It can differ from what is typed.
    text: String,
    matcher: Option<Matcher>,
    scopes: Option<Vec<Range<usize>>>,
    found: Vec<Range<usize>>,
    current: Option<Range<usize>>,
    number: usize,
    /// Where the user put the cursor.
    start: usize,
    /// The selections and the text that the matches belong to.
    seen: Ranges,
    rope: Rope,
    refresh: Option<Task<()>>,
    settle: Option<Task<()>>,
    editor_events: [Subscription; 2],
    _field_events: [Subscription; 2],
}

impl Finder {
    pub fn new(
        editor: &Entity<EditorState>,
        rules: Rules,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let field = |label: &'static str, w: &mut Window, cx: &mut Context<Self>| {
            cx.new(|cx| {
                TextareaState::new(w, cx)
                    .hint(label, w, cx)
                    .soft_wrap(false)
            })
        };
        let query = field("Find", w, cx);
        let replacement = field("Replace", w, cx);
        let typed = cx.subscribe(&query, |finder, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) && finder.rules.types {
                finder.take_query(cx);
            }
            cx.notify();
        });
        let replaced = cx.subscribe(&replacement, |finder, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                finder.settle(cx);
            }
            cx.notify();
        });
        let memory = cx.default_global::<Registry>().memory.clone();
        let options = memory.borrow().options;
        Self::follow_apps(w, cx);
        let stop = |at| cx.focus_handle().tab_index(at as isize).tab_stop(true);
        let stops = std::array::from_fn(stop);
        let finder = Self {
            editor: editor.clone(),
            query,
            replacement,
            options,
            visible: false,
            replacing: false,
            flash: None,
            room: (f32::MAX, 0.),
            art: Vec::new(),
            stops,
            last: Cell::new(0),
            invalid: false,
            keeps_place: true,
            rules,
            memory,
            text: String::new(),
            matcher: None,
            scopes: None,
            found: Vec::new(),
            current: None,
            number: 0,
            start: 0,
            seen: Vec::new(),
            rope: Rope::new(),
            refresh: None,
            settle: None,
            editor_events: Self::watch(editor, cx),
            _field_events: [typed, replaced],
        };
        let id = editor.entity_id();
        let weak = cx.weak_entity();
        cx.default_global::<Registry>().finders.insert(id, weak);
        finder
    }

    fn watch(editor: &Entity<EditorState>, cx: &mut Context<Self>) -> [Subscription; 2] {
        [
            cx.subscribe(editor, |finder, _, event: &InputEditsEvent, cx| {
                finder.edited(event, cx);
            }),
            cx.observe(editor, |finder, _, cx| finder.observed(cx)),
        ]
    }

    /// Go on in the editor that the group shows now.
    pub fn sync(&mut self, editor: &Entity<EditorState>, rules: Rules, cx: &mut Context<Self>) {
        let id = editor.entity_id();
        let weak = cx.weak_entity();
        let is_known = cx.default_global::<Registry>().finders.get(&id) == Some(&weak);
        let has_new_rules = self.rules != rules;
        self.rules = rules;
        if self.editor != *editor || !is_known {
            self.leave(cx);
            self.editor = editor.clone();
            self.editor_events = Self::watch(editor, cx);
            self.options = self.memory.borrow().options;
            self.keeps_place = true;
            self.set_start(cx);
            self.research(false, cx);
        } else if has_new_rules && self.visible {
            self.research(false, cx);
        }
        if !is_known {
            let finders = &mut cx.default_global::<Registry>().finders;
            finders.retain(|_, finder| finder.is_upgradable());
            finders.insert(id, weak);
        }
    }

    /// The group shows something else, so nothing is marked in the editor.
    pub fn leave(&mut self, cx: &mut Context<Self>) {
        let id = self.editor.entity_id();
        let weak = cx.weak_entity();
        let finders = &mut cx.default_global::<Registry>().finders;
        if finders.get(&id) == Some(&weak) {
            finders.remove(&id);
            self.found.clear();
            self.mark(cx);
        }
        self.scopes = None;
        self.refresh = None;
    }

    pub fn focused(&self, w: &Window, cx: &App) -> Option<Field> {
        let has_focus = |field: &Entity<TextareaState>| field.focus_handle(cx).is_focused(w);
        if has_focus(&self.query) {
            Some(Field::Query)
        } else if has_focus(&self.replacement) {
            Some(Field::Replacement)
        } else {
            None
        }
    }

    /// Whether the keyboard is in a field or on a button.
    pub fn has_keys(&self, w: &Window, cx: &App) -> bool {
        self.focused(w, cx).is_some() || self.on_button(w)
    }

    pub fn on_button(&self, w: &Window) -> bool {
        self.visible && self.stops.iter().any(|stop| stop.is_focused(w))
    }

    /// Before the buttons are drawn: the chevron is always there.
    pub fn forget_last(&self) {
        self.last.set(0);
    }

    /// What a button follows for the keyboard. One that can't be pressed
    /// keeps it, but Tab goes past it.
    pub fn stop(&self, id: &str, enabled: bool) -> Option<FocusHandle> {
        let at = STOPS.iter().position(|stop| *stop == id)?;
        if enabled {
            self.last.set(self.last.get().max(at));
        }
        Some(self.stops[at].clone().tab_stop(enabled))
    }

    /// Whether Tab leaves the widget from here.
    fn at_end(&self, w: &Window) -> bool {
        self.visible && self.stops[self.last.get()].is_focused(w)
    }

    pub fn field(&self, field: Field) -> &Entity<TextareaState> {
        match field {
            Field::Replacement => &self.replacement,
            _ => &self.query,
        }
    }

    pub fn focus(&self, field: Field, w: &mut Window, cx: &mut Context<Self>) {
        let state = self.field(field).clone();
        state.update(cx, |state, cx| {
            state.select_all(w, cx);
            state.focus(w, cx);
        });
    }

    pub fn has_scopes(&self) -> bool {
        self.scopes.is_some()
    }

    /// Whether there is something for the search to stay in.
    pub fn can_scope(&self, cx: &App) -> bool {
        let selections = self.editor.read(cx).selections();
        self.has_scopes() || selections.iter().any(|(range, _)| !range.is_empty())
    }

    pub fn is_editable(&self, cx: &App) -> bool {
        self.editor.read(cx).is_editable()
    }

    /// What there is to say about the matches, and whether that is bad news.
    pub fn label(&self) -> (String, bool) {
        let is_bad = self.found.is_empty() && !self.text.is_empty();
        (matches::label(self.number, self.found.len()), is_bad)
    }

    pub fn has_text(&self) -> bool {
        !self.text.is_empty()
    }

    pub fn has_many(&self) -> bool {
        self.found.len() >= MOST
    }

    /// Why the count has a plus.
    pub fn limit(&self) -> Option<String> {
        self.has_many().then(|| {
            format!(
                "Only the first {MOST} results are highlighted, but all find operations work on \
                 the entire text."
            )
        })
    }

    pub fn can_go(&self, back: bool) -> bool {
        let last = if back { 1 } else { self.found.len() };
        !self.found.is_empty() && (self.rules.loops || self.number != last)
    }

    /// What the editor shows of the search.
    pub fn found(&self) -> (&[Range<usize>], Option<&Range<usize>>) {
        (&self.found, self.current.as_ref())
    }

    pub fn scopes(&self) -> &[Range<usize>] {
        let shown = self.scopes.as_deref().filter(|_| self.visible);
        shown.unwrap_or_default()
    }

    /// What is searched for, while the marks for it show.
    pub fn shown_text(&self) -> Option<&str> {
        (self.visible && !self.text.is_empty()).then_some(self.text.as_str())
    }

    /// What a screen reader says about the matches. The current one comes with
    /// its line.
    pub fn spoken(&self, cx: &App) -> Option<String> {
        let term = self.shown_text()?;
        let count = self.found.len();
        let Some(hit) = &self.current else {
            return Some(format!("{} found for '{term}'", matches::label(0, count)));
        };
        let text = self.editor.read(cx).text();
        let at = Pos::at(text, hit.start.min(text.len()));
        let line: String = text.slice_line(at.line).chars().take(500).collect();
        let count = matches::label(self.number, count);
        let place = format!("{}:{}", at.line + 1, at.character + 1);
        let words = format!("{count} found for '{term}', at {place}");
        Some(view::roles::words([line.trim(), &*words]))
    }

    /// The lines with matches.
    pub fn lines(&self, cx: &App) -> Vec<Range<usize>> {
        let text = self.editor.read(cx).text();
        let row = |at: usize| text.offset_to_point(at.min(text.len())).row;
        let mut lines: Vec<Range<usize>> = Vec::new();
        for hit in &self.found {
            let (first, last) = (row(hit.start), row(hit.end));
            match lines.last_mut() {
                Some(lines) if lines.end >= first => lines.end = lines.end.max(last + 1),
                _ => lines.push(first..last + 1),
            }
        }
        lines
    }

    /// The rows above the first line, so that it can move out from under the
    /// widget.
    pub fn rows_above(&self, cx: &App) -> usize {
        let hides = find_widget::height(self, cx) - self.rules.top;
        if !self.visible || !self.rules.space || hides <= 0. {
            return 0;
        }
        (hides / self.rules.line.max(1.)).ceil() as usize
    }

    fn selection(&self, cx: &App) -> Range<usize> {
        self.editor.read(cx).selected_range()
    }

    fn set_start(&mut self, cx: &App) {
        let state = self.editor.read(cx);
        self.start = state.cursor();
        self.seen = state.selections();
        self.current = None;
    }

    /// Keep what the fields hold in the history once nobody types.
    fn settle(&mut self, cx: &mut Context<Self>) {
        self.settle = Some(cx.spawn(async move |finder, cx| {
            cx.background_executor().timer(SETTLED).await;
            let _ = finder.update(cx, |finder, cx| {
                let history = &mut finder.memory.borrow_mut().history;
                history.add(Field::Query, &finder.text);
                history.add(Field::Replacement, &finder.replacement.read(cx).value());
            });
        }));
    }

    /// Search for what the field holds now, and go to the first match.
    fn take_query(&mut self, cx: &mut Context<Self>) {
        let text = self.query.read(cx).value().replace('\r', "");
        if self.text != text {
            self.text = text;
            self.share(cx);
            self.settle(cx);
            self.research(true, cx);
        }
    }

    fn set_query(&mut self, text: String, w: &mut Window, cx: &mut Context<Self>) {
        let value = text.clone();
        self.query
            .update(cx, |state, cx| state.set_value(value, w, cx));
        self.text = text;
        self.share(cx);
        self.settle(cx);
    }

    /// Show the text before or after the one in a field.
    pub fn step_history(
        &mut self,
        field: Field,
        back: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let state = self.field(field).clone();
        let shown = state.read(cx).value();
        let next = (self.memory.borrow_mut().history).step(field, &shown, back);
        let Some(next) = next else {
            return;
        };
        state.update(cx, |state, cx| {
            state.set_value(next, w, cx);
            state.select_all(w, cx);
        });
        if field == Field::Query && self.rules.types {
            self.take_query(cx);
        }
        cx.notify();
    }

    fn selected_text(&self, many_lines: bool, words: bool, cx: &App) -> Option<String> {
        selected_text(&self.editor, many_lines, words, cx)
    }

    /// The same for the field, where a regular expression means itself.
    fn seed(&self, words: bool, cx: &App) -> Option<String> {
        let text = self.selected_text(false, words, cx)?;
        Some(match self.options.regex {
            true => escaped(&text),
            false => text,
        })
    }

    /// The parts of the text to search in.
    fn areas(&self, text: &str) -> Vec<Range<usize>> {
        match &self.scopes {
            Some(scopes) => matches::widened(text, scopes),
            None => std::iter::once(0..text.len()).collect(),
        }
    }

    fn research(&mut self, moves: bool, cx: &mut Context<Self>) {
        self.refresh = None;
        self.rope = self.editor.read(cx).text().clone();
        self.matcher = None;
        self.invalid = false;
        self.found.clear();
        self.current = None;
        let mut text = String::new();
        if self.visible && !self.text.is_empty() {
            self.matcher = Matcher::new(&self.text, self.options, &self.rules.separators);
            self.invalid = self.matcher.is_none();
            text = self.rope.to_string();
        }
        if let Some(matcher) = &self.matcher {
            self.found = matcher.find(&text, &self.areas(&text), MOST);
        }
        self.number = matches::number(&self.found, &self.selection(cx));
        self.mark(cx);
        if moves && self.rules.moves {
            self.go(false, self.start, cx);
        }
        cx.notify();
    }

    fn research_soon(&mut self, cx: &mut Context<Self>) {
        self.refresh = Some(cx.spawn(async move |finder, cx| {
            cx.background_executor().timer(PAUSE).await;
            let _ = finder.update(cx, |finder, cx| finder.research(false, cx));
        }));
    }

    /// Move the marks along with an edit until the text is searched again.
    fn edited(&mut self, event: &InputEditsEvent, cx: &mut Context<Self>) {
        let Some((_, last)) = event.edits().last() else {
            return;
        };
        if self.rope.len() == last.len() && self.rope == *last {
            return;
        }
        self.rope = last.clone();
        for (edit, _) in event.edits() {
            let edit = (edit.start_byte..edit.old_end_byte, edit.new_end_byte);
            self.found.retain_mut(|hit| follow(hit, &edit, false));
            if let Some(scopes) = &mut self.scopes {
                scopes.retain_mut(|scope| follow(scope, &edit, true));
            }
        }
        self.set_start(cx);
        if self.visible {
            self.research_soon(cx);
        }
    }

    fn observed(&mut self, cx: &mut Context<Self>) {
        if !self.visible {
            return;
        }
        let state = self.editor.read(cx);
        if state.selections() != self.seen {
            // The user or a command moved the cursor.
            self.set_start(cx);
            cx.notify();
        }
        let text = self.editor.read(cx).text();
        if text.len() != self.rope.len() || *text != self.rope {
            // Another view of the file or a reload replaced the text.
            self.research(false, cx);
        }
    }

    /// Show where the matches are next to the scrollbar.
    fn mark(&mut self, cx: &mut Context<Self>) {
        /// More marks than this become longer ones.
        const EXACT: usize = 1000;
        let id = self.editor.entity_id();
        let known = cx.default_global::<Registry>().rulers.remove(&id);
        if known.is_none() && self.found.is_empty() {
            return;
        }
        let color = theme::ink(
            cx,
            "editorOverviewRuler.findMatchForeground",
            0xd186167e,
            0xd186167e,
        );
        let state = self.editor.read(cx);
        let places = if self.found.len() > EXACT {
            let height = f32::from(state.input_bounds().size.height);
            let line = height / state.text().lines_len() as f32;
            let gap = (3. / line.max(f32::EPSILON)).ceil().max(2.) as usize;
            let mut merged: Vec<Range<usize>> = Vec::new();
            for lines in self.lines(cx) {
                match merged.last_mut() {
                    Some(last) if last.end + gap > lines.start => last.end = lines.end,
                    _ => merged.push(lines),
                }
            }
            let text = state.text();
            let place = |lines: Range<usize>| {
                text.line_start_offset(lines.start)..text.line_end_offset(lines.end - 1)
            };
            merged.into_iter().map(place).collect()
        } else {
            self.found.clone()
        };
        let marks = places
            .into_iter()
            .map(|range| OverviewRulerDecoration::new(range).with_color(rgba(color).into()))
            .collect();
        let (editor, ruler) = known.unwrap_or_else(|| {
            let ruler = self
                .editor
                .update(cx, |state, cx| ruler::Ruler::new(state, vec![], cx));
            (self.editor.downgrade(), ruler)
        });
        ruler.set(marks, cx);
        let rulers = &mut cx.default_global::<Registry>().rulers;
        rulers.retain(|_, (editor, _)| editor.is_upgradable());
        rulers.insert(id, (editor, ruler));
    }

    fn select(&mut self, hit: Range<usize>, cx: &mut Context<Self>) {
        self.number = (self.found.binary_search_by_key(&hit.start, |hit| hit.start))
            .map_or(0, |index| index + 1);
        self.current = Some(hit.clone());
        reveal(&self.editor, &hit, cx);
        self.editor.update(cx, |state, cx| {
            state.set_selections(vec![(hit, false)], cx);
        });
        self.seen = self.editor.read(cx).selections();
        cx.notify();
    }

    /// The matches with those that are too many to mark.
    fn all(&self, text: &str) -> Cow<'_, [Range<usize>]> {
        match &self.matcher {
            Some(matcher) if self.has_many() => {
                Cow::Owned(matcher.find(text, &self.areas(text), usize::MAX))
            }
            _ => Cow::Borrowed(&self.found),
        }
    }

    /// Select the next match after a place, or the previous one before it.
    fn go(&mut self, back: bool, at: usize, cx: &mut Context<Self>) {
        if self.found.is_empty() {
            return;
        }
        let text = self.rope.to_string();
        let steps = Steps {
            text: &text,
            found: &self.all(&text),
            number: self.number,
            by_line: self.options.regex && self.text.contains(['^', '$']),
            loops: self.rules.loops || self.has_many(),
        };
        let hit = match back {
            true => steps.previous(at),
            false => steps.next(at),
        };
        if let Some(hit) = hit {
            self.select(hit, cx);
        }
    }

    /// The numbers that Go to Match takes.
    pub fn count(&self) -> usize {
        self.found.len()
    }

    pub fn go_to(&mut self, number: usize, cx: &mut Context<Self>) {
        let hit = number.checked_sub(1).and_then(|at| self.found.get(at));
        if let Some(hit) = hit.cloned() {
            self.select(hit, cx);
        }
    }

    fn start(&mut self, start: Start, w: &mut Window, cx: &mut Context<Self>) {
        let was_visible = std::mem::replace(&mut self.visible, true);
        self.flash = None;
        if let Some(text) = start.seed {
            self.set_query(text, w, cx);
        }
        self.replacing = start.replaces || self.replacing && was_visible;
        let selections = self.editor.read(cx).selections();
        let main = self.selection(cx);
        let wants = match self.rules.scoped {
            Scoped::Never => false,
            Scoped::Always => true,
            Scoped::Multiline => self.selected_text(true, false, cx).is_some_and(has_lines),
        };
        if wants && selections.iter().any(|(range, _)| !range.is_empty()) {
            self.scopes = Some(selections.into_iter().map(|(range, _)| range).collect());
        }
        if !was_visible {
            self.keeps_place = !self.would_hide(&main, cx);
        }
        self.set_start(cx);
        self.research(false, cx);
        if let Some(field) = start.focus {
            self.focus(field, w, cx);
        }
    }

    /// Whether the widget opens on top of the selection.
    fn would_hide(&self, selection: &Range<usize>, cx: &App) -> bool {
        let state = self.editor.read(cx);
        let area = state.input_bounds();
        let height = px(find_widget::height(self, cx));
        let left = area.right() - px(find_widget::WIDTH + find_widget::RIGHT);
        [selection.start, selection.end].into_iter().any(|at| {
            let bounds = state.range_to_bounds(&(at..at));
            bounds.is_some_and(|place| {
                place.top() - area.top() < height
                    && (place.left() > left
                        || selection.start < selection.end && {
                            let text = state.text();
                            text.offset_to_point(selection.start).row
                                != text.offset_to_point(selection.end).row
                        })
            })
        })
    }

    pub fn close(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.visible = false;
        self.scopes = None;
        self.research(false, cx);
        w.focus(&self.editor.focus_handle(cx), cx);
    }

    fn step(&mut self, back: bool, w: &mut Window, cx: &mut Context<Self>) {
        let was_visible = self.visible;
        if was_visible {
            // It can differ if the text waits for the Enter key.
            if self.focused(w, cx) == Some(Field::Query) {
                self.take_query(cx);
            }
        } else {
            let seed = match self.text.is_empty() {
                true => self.seed_for_find(cx),
                false => None,
            };
            let start = Start {
                replaces: false,
                seed: seed.or_else(|| self.shared(cx)),
                focus: None,
            };
            self.start(start, w, cx);
        }
        let old = self.selection(cx);
        let from = if back { old.start } else { old.end };
        self.go(back, from, cx);
        let in_field = self.focused(w, cx) == Some(Field::Query);
        if self.rules.closes && was_visible && in_field && self.selection(cx) != old {
            self.close(w, cx);
        }
    }

    fn seed_for_find(&self, cx: &App) -> Option<String> {
        match self.rules.seed {
            Seed::Never => None,
            seed => self.seed(seed == Seed::Always, cx),
        }
    }

    pub fn toggle_replace(&mut self, cx: &mut Context<Self>) {
        self.replacing = !self.replacing && self.is_editable(cx);
        self.research(false, cx);
    }

    /// Clicks go to the first match, as typing does. Keys only mark them.
    pub fn toggle(&mut self, id: &str, moves: bool, cx: &mut Context<Self>) {
        let options = &mut self.options;
        let option = match id {
            CASE => &mut options.case,
            WORD => &mut options.word,
            REGEX => &mut options.regex,
            _ => &mut options.keep_case,
        };
        *option = !*option;
        self.memory.borrow_mut().options = self.options;
        self.research(moves, cx);
        if !self.visible {
            self.flash(cx);
        }
    }

    /// Show the options for a moment.
    pub fn flash(&mut self, cx: &mut Context<Self>) {
        self.flash = Some(cx.spawn(async move |finder, cx| {
            cx.background_executor().timer(FLASH).await;
            let _ = finder.update(cx, |finder, cx| {
                finder.flash = None;
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// Keep the box while the mouse is over it.
    pub fn hold_flash(&mut self) {
        self.flash = Some(Task::ready(()));
    }

    pub fn toggle_scope(&mut self, cx: &mut Context<Self>) {
        self.scopes = match self.scopes.take() {
            Some(_) => None,
            None => {
                let state = self.editor.read(cx);
                let selections = state.selections().into_iter().map(|(range, _)| range);
                let scopes = matches::scopes(&state.value(), selections);
                (!scopes.is_empty()).then_some(scopes)
            }
        };
        self.research(true, cx);
    }

    fn template(&self, cx: &App) -> Template {
        let text = self.replacement.read(cx).value().replace('\r', "");
        match self.options.regex {
            true => Template::parse(&text),
            false => Template::plain(&text),
        }
    }

    /// Replace the match that is selected, or select the next one.
    fn replace_one(&mut self, cx: &mut Context<Self>) -> Outcome {
        self.research(false, cx);
        let selection = self.selection(cx);
        let text = self.rope.to_string();
        let all = self.all(&text);
        let Some(hit) = matches::after(&all, selection.start).cloned() else {
            return Outcome::Done;
        };
        drop(all);
        let groups = match &self.matcher {
            Some(matcher) if hit == selection => matcher.groups_of(&text, &self.areas(&text), &hit),
            _ => None,
        };
        let Some(groups) = groups else {
            self.start = self.editor.read(cx).cursor();
            self.select(hit, cx);
            return Outcome::Done;
        };
        let new = fill(&text, &self.template(cx), &groups, self.options.keep_case);
        let end = hit.start + new.len();
        Outcome::Edit(Edit {
            edits: Tracked::new([(hit.clone(), new.len())]),
            text: [&text[..hit.start], &new, &text[hit.end..]].concat(),
            ranges: vec![(end..end, false)],
            from: Some(end),
        })
    }

    fn replace_all(&mut self, cx: &mut Context<Self>) -> Outcome {
        self.research(false, cx);
        let text = self.rope.to_string();
        let Some(matcher) = &self.matcher else {
            return Outcome::Done;
        };
        let template = self.template(cx);
        let Some(all) = matcher.groups(&text, &self.areas(&text)) else {
            return Outcome::Slow;
        };
        let Some((edits, next)) = replaced(&text, &all, &template, self.options.keep_case) else {
            return Outcome::Done;
        };
        let ranges = edits.follow(&self.editor.read(cx).selections());
        Outcome::Edit(Edit {
            edits,
            text: next,
            ranges,
            from: None,
        })
    }

    /// The owner has made this edit. The editor reports it later.
    pub fn replaced(&mut self, edit: &Edit, cx: &mut Context<Self>) {
        if let Some(scopes) = &mut self.scopes {
            let ranges = scopes.iter().map(|scope| (scope.clone(), false));
            let ranges = edit.edits.follow(&ranges.collect());
            *scopes = ranges.into_iter().map(|(range, _)| range).collect();
        }
        self.set_start(cx);
        self.start = edit.from.unwrap_or(self.start);
        self.research(edit.from.is_some(), cx);
    }

    fn select_all(&mut self, cx: &mut Context<Self>) -> Outcome {
        self.research(false, cx);
        let text = self.rope.to_string();
        let Some(matcher) = &self.matcher else {
            return Outcome::Done;
        };
        let main = self.selection(cx);
        let mut all = matcher.find(&text, &self.areas(&text), usize::MAX);
        if let Some(at) = all.iter().position(|hit| *hit == main) {
            all[..=at].rotate_right(1);
        }
        if all.is_empty() {
            return Outcome::Done;
        }
        let limit = (all.len() > self.rules.most).then_some(self.rules.most);
        all.truncate(self.rules.most);
        Outcome::Select(all.into_iter().map(|hit| (hit, false)).collect(), limit)
    }

    pub fn run(
        &mut self,
        id: &str,
        args: &Value,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Outcome {
        if !self.visible && (needs_widget(id) || id == GO_TO) {
            return Outcome::Other;
        }
        if !self.is_editable(cx) && matches!(id, REPLACE | REPLACE_ONE | REPLACE_ALL) {
            return Outcome::Done;
        }
        match id {
            FIND => {
                let start = Start {
                    replaces: false,
                    seed: self.seed_for_find(cx).or_else(|| self.shared(cx)),
                    focus: Some(Field::Query),
                };
                self.start(start, w, cx);
            }
            REPLACE => {
                let in_query = self.focused(w, cx) == Some(Field::Query);
                let seed = match self.rules.seed {
                    Seed::Never => None,
                    _ if in_query => None,
                    _ => self.seed(false, cx),
                };
                let field = match in_query || seed.is_some() {
                    true => Field::Replacement,
                    false => Field::Query,
                };
                let shared = || (!in_query).then(|| self.shared(cx)).flatten();
                let start = Start {
                    replaces: true,
                    seed: seed.or_else(shared),
                    focus: Some(field),
                };
                self.start(start, w, cx);
            }
            WITH_ARGS => self.start_with(args, w, cx),
            WITH_SELECTION => {
                let start = Start {
                    replaces: false,
                    seed: self.selected_text(true, true, cx),
                    focus: None,
                };
                self.start(start, w, cx);
            }
            NEXT | PREVIOUS => self.step(id == PREVIOUS, w, cx),
            NEXT_SELECTION | PREVIOUS_SELECTION => {
                let Some(text) = self.seed(true, cx) else {
                    return Outcome::Done;
                };
                self.set_query(text, w, cx);
                if self.visible {
                    self.research(false, cx);
                }
                self.step(id == PREVIOUS_SELECTION, w, cx);
            }
            GO_TO => return Outcome::Ask,
            CLOSE => self.close(w, cx),
            CASE | WORD | REGEX | KEEP_CASE => self.toggle(id, false, cx),
            SCOPE => self.toggle_scope(cx),
            REPLACE_ONE => return self.replace_one(cx),
            REPLACE_ALL => return self.replace_all(cx),
            SELECT_ALL => return self.select_all(cx),
            _ => return Outcome::Other,
        }
        Outcome::Done
    }

    /// Extensions and shortcuts can say what to look for and how.
    fn start_with(&mut self, args: &Value, w: &mut Window, cx: &mut Context<Self>) {
        let text = |name: &str| args[name].as_str().map(str::to_owned);
        let options = &mut self.options;
        for (name, option) in [
            ("isRegex", &mut options.regex),
            ("matchWholeWord", &mut options.word),
            ("isCaseSensitive", &mut options.case),
            ("preserveCase", &mut options.keep_case),
        ] {
            *option = args[name].as_bool().unwrap_or(*option);
        }
        self.memory.borrow_mut().options = self.options;
        let replacement = text("replaceString");
        let seed = match text("searchString") {
            None if self.text.is_empty() => self.seed_for_find(cx).or_else(|| self.shared(cx)),
            text => text,
        };
        let start = Start {
            replaces: replacement.is_some() && self.is_editable(cx),
            seed,
            focus: Some(Field::Query),
        };
        if let Some(text) = replacement {
            self.replacement
                .update(cx, |state, cx| state.set_value(text, w, cx));
        }
        if args["findInSelection"] == true {
            let selections = self.editor.read(cx).selections();
            let ranges = selections.into_iter().map(|(range, _)| range);
            self.scopes = Some(ranges.filter(|range| !range.is_empty()).collect());
            self.scopes.take_if(|scopes| scopes.is_empty());
        }
        self.start(start, w, cx);
    }
}

fn has_lines(text: String) -> bool {
    text.contains('\n')
}

/// Move a range along with an edit. Returns whether it is still there.
fn follow(range: &mut Range<usize>, edit: &(Range<usize>, usize), grows: bool) -> bool {
    let (old, new_end) = edit;
    let shift = |at: usize| at - old.end + new_end;
    if range.end < old.start || range.end == old.start && !grows {
        return true;
    }
    if range.start >= old.end && !(grows && range.start == old.end) {
        *range = shift(range.start)..shift(range.end);
        return true;
    }
    let end = if range.end >= old.end {
        shift(range.end)
    } else {
        *new_end
    };
    *range = range.start.min(old.start)..end;
    grows
}

/// A text as a regular expression that finds it.
fn escaped(text: &str) -> String {
    let mut result = String::with_capacity(text.len());
    for c in text.chars() {
        if "\\{}*+?|^$.[]()".contains(c) {
            result.push('\\');
        }
        result.push(c);
    }
    result
}

/// Scroll by the rows that come or go above the text, so that it stays where
/// it is. The first lines move down if the widget opens over a selection.
pub(super) fn make_room(editor: &Entity<EditorState>, old: usize, new: usize, cx: &mut App) {
    let finder = of(editor.entity_id(), cx);
    let keeps = finder.is_none_or(|finder| finder.read(cx).keeps_place);
    if old == new || !keeps && new > old {
        return;
    }
    editor.update(cx, |state, cx| {
        if let Some(line) = state.line_height() {
            let moved = (new as f64 - old as f64) * f64::from(f32::from(line));
            state.set_scroll_y_f64((state.scroll_y_f64() - moved).min(0.), cx);
        }
    });
}

/// The text of the selection, or the word at the cursor.
fn selected_text(
    editor: &Entity<EditorState>,
    many_lines: bool,
    words: bool,
    cx: &App,
) -> Option<String> {
    let state = editor.read(cx);
    let (text, range) = (state.text(), state.selected_range());
    if range.is_empty() {
        let row = text.offset_to_point(range.start).row;
        let start = text.line_start_offset(row);
        let line = text.slice(start..text.line_end_offset(row)).to_string();
        let word = multi_cursor::word(&line, range.start - start);
        return (words && !word.is_empty()).then(|| line[word].to_owned());
    }
    let is_line = !text.slice(range.clone()).chars().any(|c| c == '\n');
    let fits = range.len() < LONGEST && (many_lines || is_line);
    fits.then(|| text.slice(range).to_string())
}

/// What takes the place of a match.
pub(super) fn fill(
    text: &str,
    template: &Template,
    groups: &matches::Groups,
    keep_case: bool,
) -> String {
    let texts = groups.iter().map(|group| Some(&text[group.clone()?]));
    template.fill(&texts.collect::<Vec<_>>(), keep_case)
}

/// A text with all matches replaced. None if that changes nothing or makes it
/// too long.
pub(super) fn replaced(
    text: &str,
    all: &[matches::Groups],
    template: &Template,
    keep_case: bool,
) -> Option<(Tracked, String)> {
    let mut edits = Vec::with_capacity(all.len());
    let mut next = String::with_capacity(text.len());
    let mut done = 0;
    for groups in all {
        let Some(hit) = groups[0].clone() else {
            continue;
        };
        let new = fill(text, template, groups, keep_case);
        next.push_str(&text[done..hit.start]);
        next.push_str(&new);
        done = hit.end;
        edits.push((hit, new.len()));
    }
    next.push_str(&text[done..]);
    let fits = next.len() <= editor_commands::LIMIT.max(text.len());
    (fits && next != text).then(|| (Tracked::new(edits), next))
}

/// Open the folds around a place, and scroll there if it is out of sight.
pub(super) fn reveal(editor: &Entity<EditorState>, range: &Range<usize>, cx: &mut App) {
    let text = editor.read(cx).text();
    let (start, end) = (Pos::at(text, range.start), Pos::at(text, range.end));
    editor.update(cx, |state, cx| {
        for at in [start, end] {
            let at = lsp_types::Position::new(at.line as u32, at.character as u32);
            state.unfold_at(at, cx);
        }
    });
    Workbench::reveal_editor(editor, start, end, 2, cx);
}
