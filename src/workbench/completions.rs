//! Suggestions while someone types. A session belongs to one place in one
//! file: typing on only filters its list, and leaving the place ends it. What
//! a suggestion inserts is decided by the host, after an explicit choice.
use super::*;
use document::snippets::{Snippet, Tabstop};
use gpui::{App, Bounds, EntityId, Pixels, WeakEntity};
use gpui_kit::component::input::{CompletionProvider, Rope, RopeExt};
use lsp_types::{
    CompletionContext, CompletionResponse, InlineCompletionContext, InlineCompletionItem,
    InlineCompletionResponse,
};
use std::{cell::Cell, collections::HashMap, ops::Range, rc::Rc};

mod accept;
mod best;
mod distance;
mod fields;
mod follow;
mod ghost;
pub(super) mod keys;
pub(crate) mod layout;
mod longer;
mod memory;
mod model;
mod place;
mod quick;
pub(crate) mod score;
mod snippets;
mod store;

pub(super) use follow::Cause;
pub(super) use memory::Memory;
pub(super) use model::{Item, Model, Row};
use place::Place;
use snippets::{caret_offset, replacement};

// This hook runs only on text input. Silent edits (paste, undo, host updates)
// bypass it. Keep the trigger until Change has published the new document.
pub(super) struct Typing {
    last: Cell<Option<(usize, char)>>,
    // The end of any typed text, also when it has several characters.
    end: Cell<Option<char>>,
    // The caret is reported before the text. This is where it came from.
    before: std::cell::RefCell<Option<document::Before>>,
    owner: WeakEntity<Workbench>,
    editor: EntityId,
}

impl CompletionProvider for Typing {
    fn is_completion_trigger(&self, start: usize, text: &str, cx: &mut App) -> bool {
        let text = auto_indent::pairs::typed_part(text, cx);
        if text.is_empty() {
            return false;
        }
        if let Some(last) = text.chars().last() {
            self.end.set(Some(last));
        }
        self.last.set(
            text.chars()
                .next()
                .filter(|ch| ch.len_utf8() == text.len() && !ch.is_control())
                .map(|ch| (start + text.len(), ch)),
        );
        // Workbench owns the popup and resolves items through the host.
        false
    }

    // The workbench has already debounced the request and checked its
    // version. GPUI asks for the selected suffix again when we cycle items.
    fn inline_completion_debounce(&self) -> Duration {
        Duration::ZERO
    }

    fn inline_completion(
        &self,
        _: &Rope,
        offset: usize,
        _: InlineCompletionContext,
        _: &mut Window,
        cx: &mut App,
    ) -> Task<anyhow::Result<InlineCompletionResponse>> {
        let text = self
            .owner
            .read_with(cx, |wb, _| {
                let suggested = wb.completion.ghost_text(self.editor, offset);
                suggested.map(str::to_owned).or_else(|| {
                    let text = wb.inline.preview(self.editor, offset)?;
                    // The editor leaves room for text with colors, which are
                    // painted over it.
                    let clear = |ch| if ch == '\n' { ch } else { ' ' };
                    Some(match wb.inline.is_tinted() {
                        true => text.chars().map(clear).collect(),
                        false => text.to_owned(),
                    })
                })
            })
            .ok()
            .flatten();
        let items = text
            .into_iter()
            .map(|insert_text| InlineCompletionItem {
                insert_text,
                filter_text: None,
                range: None,
                command: None,
                insert_text_format: None,
            })
            .collect();
        Task::ready(Ok(InlineCompletionResponse::Array(items)))
    }

    fn completions(
        &self,
        _: &Rope,
        _: usize,
        _: CompletionContext,
        _: &mut Window,
        _: &mut App,
    ) -> Task<anyhow::Result<CompletionResponse>> {
        Task::ready(Ok(CompletionResponse::Array(Vec::new())))
    }
}

impl Typing {
    pub(super) fn attach(editor: &Entity<EditorState>, cx: &mut Context<Workbench>) -> Rc<Self> {
        let typing = Rc::new(Self {
            last: Cell::new(None),
            end: Cell::new(None),
            before: Default::default(),
            owner: cx.weak_entity(),
            editor: editor.entity_id(),
        });
        editor.update(cx, |state, _| {
            state.lsp_mut().completion_provider = Some(typing.clone())
        });
        typing
    }

    pub(super) fn take(&self) -> Option<(usize, char)> {
        self.last.take()
    }

    pub(super) fn take_end(&self) -> Option<char> {
        self.end.take()
    }

    /// Whether a typed character has not reached the document yet.
    pub(super) fn pending(&self) -> bool {
        self.last.get().is_some()
    }

    /// Call this before the selections of a document change.
    pub(super) fn keep(&self, before: impl FnOnce() -> document::Before) {
        let mut kept = self.before.borrow_mut();
        if self.pending() && kept.is_none() {
            *kept = Some(before());
        }
    }

    /// The document as it was, if that is not its current state.
    pub(super) fn before(&self) -> Option<document::Before> {
        self.before.take()
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum State {
    /// Somebody asked and no answer came yet.
    Loading,
    /// Nothing fits.
    Empty,
    Open,
    /// Nothing fits any more. The last list stays because somebody asked.
    Frozen,
}

/// What is on screen.
pub(super) struct Menu {
    /// Tells one list from the next one.
    pub number: u64,
    pub state: State,
    pub selected: Option<usize>,
    pub scroll: UniformListScrollHandle,
    /// The values of a snippet field instead of suggestions.
    pub choice: bool,
    pub automatic: bool,
    /// Set if this is not the list of the current session: values of a
    /// snippet field, or the last list while a new one loads.
    model: Option<Model>,
}

/// The bounds of the list and of the panel, if it is open.
type Frames = (Bounds<Pixels>, Option<Bounds<Pixels>>);

#[derive(Default)]
pub(super) struct Completions {
    next: u64,
    trigger: Option<Trigger>,
    menu: Option<Menu>,
    ghost: Option<ghost::Ghost>,
    longer: Option<longer::Longer>,
    /// The line with grey text of an extension whose place the list took.
    covered: Option<String>,
    /// A question that waits for a moment without typing.
    delay: Option<Task<()>>,
    /// The question that waits for the grey text at the cursor.
    waiting: Option<Waiting>,
    /// Where an automatic list closed because nothing fitted any more.
    closed: Option<(usize, String)>,
    /// Whether the session had something to show.
    showed: bool,
    /// The text and cursor that this session knows.
    seen: Option<follow::Seen>,
    cause: Option<Cause>,
    typed: Option<char>,
    /// The last key takes away what is in front of the cursor.
    pub erasing: bool,
    accepting: Option<accept::Accepting>,
    tab: best::Tab,
    /// The file, and the characters that ask for suggestions there.
    characters: (PathBuf, String),
    /// More about suggestions, by their number.
    details: HashMap<u64, Details>,
    /// What the panel shows until it knows more.
    last_details: Option<u64>,
    pub panel: Panel,
    /// How many rows are on screen.
    pub page: Cell<usize>,
    /// Where the list and the panel are.
    pub frames: Cell<Option<Frames>>,
    /// An edge that somebody moves.
    pub drag: Option<layout::Drag>,
    pub memory: Memory,
    pub stored: store::Stored,
    transform_timer: Option<(u64, Task<()>)>,
}

pub(super) enum Details {
    Asked,
    /// The answer takes so long that the panel says so.
    Slow,
    Known(Box<Known>),
}

pub(super) struct Known {
    pub details: host::CompletionDetails,
    pub text: Option<Entity<gpui_kit::component::text::TextViewState>>,
}

/// The panel with everything about one suggestion.
#[derive(Default)]
pub(super) struct Panel {
    /// Keys go to the panel instead of the list.
    pub focused: bool,
    /// Tell why a suggestion is where it is.
    pub explain: bool,
    pub scroll: gpui::ScrollHandle,
    /// Chosen by dragging, until the list closes.
    pub size: Option<(f32, f32)>,
}

struct Waiting {
    seen: follow::Seen,
    _limit: Task<()>,
}

/// One question for suggestions and its answer.
struct Trigger {
    session: u64,
    path: PathBuf,
    /// Where the question was asked.
    place: Place,
    /// Asked by typing instead of a command.
    auto: bool,
    character: bool,
    /// Do not show the list.
    shy: bool,
    /// Only snippets with a certain name.
    prefix: bool,
    /// Show the best one as grey text instead of a list.
    quiet: bool,
    chosen: usize,
    model: Option<Model>,
    _loading: Option<Task<()>>,
}

#[derive(Default)]
struct Ask {
    auto: bool,
    shy: bool,
    character: Option<char>,
    /// Ask only those that had more.
    incomplete: bool,
    /// Keep the open list until the answer comes.
    again: bool,
    /// A new word can use what is known already.
    reuse: bool,
    /// Ask only those that were asked before.
    requested: bool,
    /// Ask only for snippets whose name is in front of the cursor.
    prefix: bool,
    /// Answer with grey text.
    quiet: bool,
}

impl Completions {
    pub(super) fn load() -> Self {
        Self {
            stored: store::Stored::load(),
            ..Default::default()
        }
    }

    fn is_choice(&self) -> bool {
        self.menu.as_ref().is_some_and(|menu| menu.choice)
    }

    pub(super) fn menu(&self) -> Option<&Menu> {
        self.menu.as_ref()
    }

    /// The list on screen.
    pub(super) fn model(&self) -> Option<&Model> {
        let menu = self.menu.as_ref()?;
        if matches!(menu.state, State::Loading | State::Empty) {
            return None;
        }
        let current = || self.trigger.as_ref()?.model.as_ref();
        menu.model.as_ref().or_else(current)
    }

    pub(super) fn rows(&self) -> usize {
        self.model().map_or(0, |model| model.rows.len())
    }

    pub(super) fn focused(&self) -> Option<&Item> {
        self.model()?.row(self.menu.as_ref()?.selected?)
    }

    pub(super) fn details(&self, id: u64) -> Option<&Details> {
        self.details.get(&id)
    }

    /// The last suggestion with known details.
    pub(super) fn last_details(&self) -> Option<&Known> {
        match self.details.get(&self.last_details?)? {
            Details::Known(known) => Some(known),
            _ => None,
        }
    }

    /// Another host may know other providers and snippets.
    pub(super) fn forget_host(&mut self) {
        self.characters = Default::default();
        self.tab = Default::default();
        self.accepting = None;
    }

    fn number(&mut self) -> u64 {
        self.next += 1;
        self.next
    }
}

impl Workbench {
    /// The editor that suggestions can work with now.
    fn suggestion_editor(&self, window: &Window, cx: &App) -> Option<&Document> {
        let doc = self.tabs.get(self.active)?.open_text()?;
        (self.picker.is_none()
            && doc.editor.focus_handle(cx).is_focused(window)
            && doc.editor.read(cx).is_editable())
        .then_some(doc)
    }

    pub(super) fn completion_editor(&self, window: &Window, cx: &App) -> Option<&Document> {
        self.suggestion_editor(window, cx).filter(|doc| {
            let state = doc.editor.read(cx);
            !state.is_composing() && (self.completion.is_choice() || state.selections().len() == 1)
        })
    }

    pub(super) fn suggest_flag(&self, doc: &Document, key: &str, default: bool) -> bool {
        self.suggest_setting(doc, key).as_bool().unwrap_or(default)
    }

    pub(super) fn suggest_setting(&self, doc: &Document, key: &str) -> &Value {
        self.settings.at(doc.place(), key, doc.language())
    }

    pub(super) fn typed(
        &mut self,
        end: usize,
        ch: char,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(doc) = self.completion_editor(window, cx) else {
            return;
        };
        if self.host.is_none()
            || !self.inline_in_snippet(doc)
            || doc.key().is_none()
            || doc.editor.read(cx).selected_range() != (end..end)
        {
            return;
        }
        let version = doc.version;
        if doc.snippet.is_some() {
            self.schedule_inline(end, version, window, cx);
            return;
        }
        if matches!(ch, '>' | '/' | '=')
            && doc.language() == "html"
            && self.builtin_languages().html
        {
            self.send(
                json!({"type":"language","feature":"htmlAutoInsert","path":doc.key(),
                "version":version,"position":doc.current_selection(cx).1,"character":ch}),
            );
        }
        if self
            .settings
            .at(doc.place(), "editor.formatOnType", doc.language())
            == true
        {
            self.send(
                json!({"type":"language","feature":"formatOnType","path":doc.key(),
                "version":version,"position":doc.current_selection(cx).1,"character":ch}),
            );
        }
        self.schedule_inline(end, version, window, cx);
    }

    pub(super) fn complete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let doc = self.suggestion_editor(window, cx);
        let grey = doc.and_then(|doc| self.grey_line(doc, cx));
        if !doc.is_some_and(|doc| self.stays_beside_list(doc, true)) {
            self.cancel_inline(false, cx);
        }
        self.completion.covered = grey;
        if self.show_snippet_choices(window, cx) {
            return;
        }
        let ready = self
            .suggestion_editor(window, cx)
            .is_some_and(|doc| doc.key().is_some());
        if self.picker.is_none() && !(ready && self.host.is_some()) {
            let text = "Open a document and load a completion provider first.";
            self.message("info", text, cx);
            return;
        }
        self.ask(Ask::default(), window, cx);
    }

    fn ask(&mut self, ask: Ask, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let ready = self.suggestion_editor(window, cx).and_then(|doc| {
            let path = doc
                .key()
                .map(Path::to_owned)
                .filter(|_| self.host.is_some())?;
            let preview = self.suggest_flag(doc, "editor.suggest.preview", false);
            let place = self.typing_place(doc, cx);
            Some((path, place, follow::Seen::new(doc, cx), preview))
        });
        let Some((path, place, seen, preview)) = ready else {
            self.cancel_completion(cx);
            return false;
        };
        self.end_session(ask.again, cx);
        if !ask.again {
            self.completion.showed = false;
        }
        let session = self.completion.number();
        let (anchor, position) = seen.selection;
        let trigger = match ask.character {
            Some(_) => Some("character"),
            None => ask.incomplete.then_some("incomplete"),
        };
        let only = match (ask.prefix, ask.requested) {
            (true, _) => Some("prefix"),
            (_, true) => Some("requested"),
            _ => None,
        };
        let plain = ask.quiet || preview || self.inline.asks();
        self.send(
            json!({"type":"complete","session":session,"path":path,"version":seen.version,
            "anchor":anchor,"position":position,"trigger":trigger,"character":ask.character,
            "retrigger":ask.again,"reuse":ask.reuse,"only":only,"plain":plain}),
        );
        let loading = (!ask.auto && self.completion.menu.is_none()).then(|| {
            // A quick answer needs no words about it.
            let patience = Duration::from_millis(if ask.shy { 250 } else { 50 });
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(patience).await;
                let _ = this.update(cx, |app, cx| app.show_loading(session, cx));
            })
        });
        self.completion.seen = Some(seen);
        self.completion.trigger = Some(Trigger {
            session,
            path,
            place,
            auto: ask.auto,
            character: ask.character.is_some(),
            shy: ask.shy,
            prefix: ask.prefix,
            quiet: ask.quiet,
            chosen: 0,
            model: None,
            _loading: loading,
        });
        true
    }

    fn show_loading(&mut self, session: u64, cx: &mut Context<Self>) {
        let waits = |t: &Trigger| t.session == session && t.model.is_none();
        if self.completion.menu.is_none() && self.completion.trigger.as_ref().is_some_and(waits) {
            self.completion.menu = Some(self.empty_menu(State::Loading));
            cx.notify();
        }
    }

    fn empty_menu(&mut self, state: State) -> Menu {
        Menu {
            number: self.completion.number(),
            state,
            selected: None,
            scroll: Default::default(),
            choice: false,
            automatic: false,
            model: None,
        }
    }

    /// Ends the session. `again` keeps its list on screen for the next one.
    fn end_session(&mut self, again: bool, cx: &mut Context<Self>) -> bool {
        self.completion.delay = None;
        self.completion.waiting = None;
        self.completion.closed = None;
        let trigger = self.completion.trigger.take();
        let active = trigger.is_some();
        if again {
            if let Some(menu) = &mut self.completion.menu
                && menu.model.is_none()
                && let Some(model) = trigger.and_then(|trigger| trigger.model)
            {
                menu.model = Some(model);
            }
            return active;
        }
        self.clear_ghost(cx);
        self.hide_suggestions(cx) || active
    }

    fn hide_suggestions(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(menu) = self.completion.menu.take() else {
            return false;
        };
        self.drop_longer();
        self.completion.covered = None;
        self.completion.details.clear();
        self.completion.last_details = None;
        self.completion.panel.focused = false;
        self.completion.panel.size = None;
        self.completion.drag = None;
        if !menu.choice {
            self.keep_menu_size(cx);
        }
        cx.notify();
        true
    }

    /// Closes the list and forgets every question. Tells whether there was one.
    pub(super) fn cancel_completion(&mut self, cx: &mut Context<Self>) -> bool {
        let waiting = self.completion.delay.is_some() || self.completion.waiting.is_some();
        let asked = self.completion.trigger.is_some();
        let active = self.end_session(false, cx);
        if asked {
            let session = self.completion.next;
            self.send(json!({"type":"dismissCompletion","session":session}));
        }
        self.completion.tab.fallback = None;
        self.completion.covered = None;
        active || waiting
    }

    pub(super) fn suggestions(
        &mut self,
        list: host::CompletionList,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let asked = |t: &&mut Trigger| {
            t.session == list.session && t.path == list.path && t.model.is_none()
        };
        if self.completion.trigger.as_mut().filter(asked).is_none() {
            return;
        }
        let Some(doc) = self.suggestion_editor(window, cx).filter(|_| !list.none) else {
            self.finish_tab(window, cx);
            self.cancel_completion(cx);
            return;
        };
        let composing = doc.editor.read(cx).is_composing();
        let mut model = Model::new(list.items, self.list_rules(doc));
        self.measure_distances(doc, &mut model, cx);
        let trigger = self.completion.trigger.as_mut().unwrap();
        trigger.model = Some(model);
        trigger._loading = None;
        // Unfinished input fits nothing. Its end looks at the list again.
        if !composing {
            self.follow_suggestions(false, false, window, cx);
        }
    }

    fn list_rules(&self, doc: &Document) -> model::Rules {
        use model::Snippets;
        model::Rules {
            snippets: match self
                .suggest_setting(doc, "editor.snippetSuggestions")
                .as_str()
            {
                Some("top") => Snippets::Top,
                Some("bottom") => Snippets::Bottom,
                Some("none") => Snippets::None,
                _ => Snippets::Inline,
            },
            graceful: self.suggest_flag(doc, "editor.suggest.filterGraceful", true),
            word_start: self.suggest_flag(doc, "editor.suggest.matchOnWordStartOnly", true),
        }
    }

    fn measure_distances(&self, doc: &Document, model: &mut Model, cx: &App) {
        if !self.suggest_flag(doc, "editor.suggest.localityBonus", false) {
            return;
        }
        let Some(trigger) = &self.completion.trigger else {
            return;
        };
        let rules = self.language_rules.get(doc.language());
        let rope = doc.editor.read(cx).text();
        let caret = Pos {
            line: trigger.place.line,
            character: trigger.place.column,
        };
        self.measure(doc, caret.byte(rope), trigger.place.typed(), model, &rules);
        model.measured.clone_from(&trigger.place.leading);
    }
}
