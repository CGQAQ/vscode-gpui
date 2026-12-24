//! Going to what a language extension found for a name. With several places,
//! settings choose between a view that shows them all and F12 for the next.
use super::*;
use gpui::{App, rgba};
use gpui_kit::component::input::{
    InputHitArea, RangeDecoration, RangeDecorationCollection, RangeDecorationStyle, Rope,
};
use language::Target;
use std::rc::Rc;

pub(super) mod places;
use places::Places;

pub(super) const NEXT: &str = "editor.gotoNextSymbolFromResult";
pub(super) const CANCEL: &str = "editor.gotoNextSymbolFromResult.cancel";
const STATUS: &str = "goto.symbol";

/// What to look for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Definition,
    Declaration,
    TypeDefinition,
    Implementation,
    References,
}

impl Kind {
    fn feature(self) -> &'static str {
        match self {
            Self::Definition => "definition",
            Self::Declaration => "declaration",
            Self::TypeDefinition => "typeDefinition",
            Self::Implementation => "implementation",
            Self::References => "references",
        }
    }

    pub(super) fn title(self) -> &'static str {
        match self {
            Self::Definition => "Definitions",
            Self::Declaration => "Declarations",
            Self::TypeDefinition => "Type Definitions",
            Self::Implementation => "Implementations",
            Self::References => "References",
        }
    }

    /// The settings for several places, and for a cursor that is there already.
    fn settings(self) -> (&'static str, &'static str) {
        match self {
            Self::Definition => (
                "editor.gotoLocation.multipleDefinitions",
                "editor.gotoLocation.alternativeDefinitionCommand",
            ),
            Self::Declaration => (
                "editor.gotoLocation.multipleDeclarations",
                "editor.gotoLocation.alternativeDeclarationCommand",
            ),
            Self::TypeDefinition => (
                "editor.gotoLocation.multipleTypeDefinitions",
                "editor.gotoLocation.alternativeTypeDefinitionCommand",
            ),
            Self::Implementation => (
                "editor.gotoLocation.multipleImplementations",
                "editor.gotoLocation.alternativeImplementationCommand",
            ),
            Self::References => (
                "editor.gotoLocation.multipleReferences",
                "editor.gotoLocation.alternativeReferenceCommand",
            ),
        }
    }

    /// The other command as long as no settings name one.
    fn other(self) -> &'static str {
        match self {
            Self::Implementation | Self::References => "",
            _ => "editor.action.goToReferences",
        }
    }

    fn nothing(self, word: Option<&str>) -> String {
        let what = match self {
            Self::Definition => "No definition found",
            Self::Declaration => "No declaration found",
            Self::TypeDefinition => "No type definition found",
            Self::Implementation => "No implementation found",
            Self::References => "No references found",
        };
        match word {
            Some(word) => format!("{what} for '{word}'"),
            None => what.to_owned(),
        }
    }
}

/// How a command shows what it finds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Way {
    /// Empty for a click, which is not a command.
    id: &'static str,
    kind: Kind,
    side: bool,
    peek: bool,
    /// Say nothing when there is nothing.
    quiet: bool,
}

/// The commands with their names in VS Code.
const WAYS: [(&str, &str, Kind, bool, bool); 11] = {
    use Kind::*;
    [
        (
            "definition",
            "editor.action.revealDefinition",
            Definition,
            false,
            false,
        ),
        (
            "editor.action.revealDefinitionAside",
            "editor.action.revealDefinitionAside",
            Definition,
            true,
            false,
        ),
        (
            "editor.action.peekDefinition",
            "editor.action.peekDefinition",
            Definition,
            false,
            true,
        ),
        (
            "declaration",
            "editor.action.revealDeclaration",
            Declaration,
            false,
            false,
        ),
        (
            "editor.action.peekDeclaration",
            "editor.action.peekDeclaration",
            Declaration,
            false,
            true,
        ),
        (
            "typeDefinition",
            "editor.action.goToTypeDefinition",
            TypeDefinition,
            false,
            false,
        ),
        (
            "editor.action.peekTypeDefinition",
            "editor.action.peekTypeDefinition",
            TypeDefinition,
            false,
            true,
        ),
        (
            "implementation",
            "editor.action.goToImplementation",
            Implementation,
            false,
            false,
        ),
        (
            "editor.action.peekImplementation",
            "editor.action.peekImplementation",
            Implementation,
            false,
            true,
        ),
        (
            "references",
            "editor.action.goToReferences",
            References,
            false,
            false,
        ),
        (
            "editor.action.referenceSearch.trigger",
            "editor.action.referenceSearch.trigger",
            References,
            false,
            true,
        ),
    ]
};

pub(super) fn way(name: &str) -> Option<Way> {
    WAYS.iter()
        .find(|(id, other, ..)| *id == name || *other == name)
        .map(|&(id, _, kind, side, peek)| Way {
            id,
            kind,
            side,
            peek,
            quiet: false,
        })
}

/// Stops to look for places.
pub(super) const STOP: &str = "editor.cancelOperation";

pub(super) fn handles(id: &str) -> bool {
    matches!(id, NEXT | CANCEL | STOP) || way(id).is_some()
}

/// What to do with several places.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Several {
    #[default]
    Peek,
    GoAndPeek,
    Go,
}

impl Several {
    fn parse(value: Option<&str>) -> Self {
        match value {
            Some("gotoAndPeek") => Self::GoAndPeek,
            Some("goto") => Self::Go,
            _ => Self::Peek,
        }
    }
}

struct Asked {
    id: u64,
    way: Way,
    /// The editor in another window that asked.
    window: Option<u64>,
    /// Commands that have already led here. They do not run twice.
    before: Vec<&'static str>,
    /// Where the answer belongs. Moving the cursor away cancels it.
    at: Pos,
    /// Open a view with this title even if it stays empty.
    find: bool,
}

/// Where F12 goes next.
struct Walk {
    places: Rc<Places>,
    at: usize,
}

#[derive(Default)]
pub(super) struct Goto {
    sequence: u64,
    asked: Option<Asked>,
    walk: Option<Walk>,
    flash: Option<(RangeDecorationCollection, Task<()>)>,
}

/// Several places and what to do with them.
struct Shown<'a> {
    title: &'static str,
    window: Option<u64>,
    several: Several,
    side: bool,
    peek: bool,
    places: &'a Rc<Places>,
}

impl Goto {
    /// Whether an extension still looks for places.
    pub(super) fn is_asking(&self) -> bool {
        self.asked
            .as_ref()
            .is_some_and(|asked| asked.window.is_none())
    }
}

impl Workbench {
    fn stop_asking(&mut self, cx: &mut Context<Self>) {
        if let Some(asked) = self.goto.asked.take_if(|asked| asked.window.is_none()) {
            self.send(json!({"type":"cancelPlaces","ask":asked.id}));
            cx.notify();
        }
    }

    pub(super) fn stop_key(
        &mut self,
        key: &gpui::Keystroke,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let editor = self.tabs.get(self.active).and_then(Tab::text_editor);
        let stops = key.key == "escape"
            && !key.modifiers.modified()
            && self.goto.is_asking()
            && editor.is_some_and(|editor| editor.focus_handle(cx).is_focused(w));
        if stops {
            self.stop_asking(cx);
        }
        stops
    }

    /// Run one of the commands that go somewhere.
    pub(super) fn go_command(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        match id {
            NEXT => self.go_to_next_symbol(w, cx),
            CANCEL => self.end_symbols(cx),
            _ => {
                if let Some(way) = way(id) {
                    self.ask_places(way, vec![], None, cx);
                }
            }
        }
    }

    /// Follow the name under a click. A click that opens to the side has also
    /// added a cursor, which remains when the name leads nowhere.
    pub(super) fn go_to_click(
        &mut self,
        point: gpui::Point<gpui::Pixels>,
        side: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(doc) = self.tabs.get(self.active).and_then(Tab::text) else {
            return;
        };
        let state = doc.editor.read(cx);
        let Some(InputHitArea::Text { offset, .. }) = state.hit_test(point).map(|hit| hit.area)
        else {
            return;
        };
        let at = Pos::at(state.text(), offset);
        if !side {
            self.set_selection(self.active, at, at, cx);
        }
        self.go_to_name(offset, side, cx);
    }

    /// Follow the name at a place of the text in front.
    pub(super) fn go_to_name(&mut self, offset: usize, side: bool, cx: &mut Context<Self>) {
        let Some(doc) = self.tabs.get(self.active).and_then(Tab::read_text) else {
            return;
        };
        let key = "editor.definitionLinkOpensInPeek";
        let peek = !side && self.settings.at(doc.path.as_deref(), key, doc.language()) == true;
        let at = Pos::at(doc.editor.read(cx).text(), offset);
        let way = Way {
            id: "",
            kind: Kind::Definition,
            side,
            peek,
            quiet: true,
        };
        self.ask_places(way, vec![], Some(at), cx);
    }

    /// Show the references of a place in another file, as extensions ask for.
    pub(super) fn find_references(
        &mut self,
        path: &Path,
        at: Pos,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.go_to_origin(path, at, w, cx) {
            return false;
        }
        let way = Way {
            peek: true,
            quiet: true,
            ..way("references").unwrap()
        };
        self.ask_places(way, vec![], None, cx);
        if let Some(asked) = &mut self.goto.asked {
            asked.find = true;
        }
        true
    }

    /// Run one of the commands at the cursor of another window.
    pub(super) fn window_places(&mut self, window: u64, id: &str, cx: &mut Context<Self>) {
        if let Some(way) = way(id) {
            self.ask_places_in(Some(window), way, vec![], None, cx);
        }
    }

    /// Follow the name under a click in another window.
    pub(super) fn go_from_window(&mut self, window: u64, offset: usize, cx: &mut Context<Self>) {
        let Some((doc, _)) = self.window_cursor(window, cx) else {
            return;
        };
        let at = Pos::at(doc.editor.read(cx).text(), offset);
        let way = Way {
            id: "",
            quiet: true,
            ..way("definition").unwrap()
        };
        self.ask_places_in(Some(window), way, vec![], Some(at), cx);
    }

    /// The text that a question is about, and its cursor.
    fn asked_text(&self, window: Option<u64>, cx: &App) -> Option<(&Document, Pos)> {
        if let Some(id) = window {
            return self.window_cursor(id, cx);
        }
        let doc = self.tabs.get(self.active)?.read_text()?;
        Some((doc, doc.current_selection(cx).1))
    }

    /// Ask about a position, or else about the cursor.
    fn ask_places(
        &mut self,
        way: Way,
        before: Vec<&'static str>,
        at: Option<Pos>,
        cx: &mut Context<Self>,
    ) {
        self.ask_places_in(None, way, before, at, cx);
    }

    fn ask_places_in(
        &mut self,
        window: Option<u64>,
        way: Way,
        before: Vec<&'static str>,
        at: Option<Pos>,
        cx: &mut Context<Self>,
    ) {
        let text = self.asked_text(window, cx);
        let path = text.and_then(|(doc, _)| doc.key());
        let (Some((doc, cursor)), Some(path), Some(_)) = (text, path, &self.host) else {
            if !way.quiet {
                let text = "Open a document and load a language extension first.";
                self.message("info", text, cx);
            }
            return;
        };
        let at = at.unwrap_or(cursor);
        let id = self.goto.sequence + 1;
        self.send(json!({
            "type":"language", "feature":way.kind.feature(), "ask":id, "path":path,
            "version":doc.version, "position":at,
            "compact":way.kind == Kind::References && !way.peek,
            "elsewhere":window.is_some(),
        }));
        self.goto.sequence = id;
        self.goto.asked = Some(Asked {
            id,
            way,
            window,
            before,
            at,
            find: false,
        });
    }

    pub(super) fn places_found(
        &mut self,
        result: host::Lookup,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(asked) = self
            .goto
            .asked
            .take_if(|asked| Some(asked.id) == result.ask)
        else {
            return;
        };
        let window = asked.window;
        let Some((doc, cursor)) = self.asked_text(window, cx) else {
            return;
        };
        let adds_cursor = asked.way.side && asked.way.id.is_empty();
        if doc.key() != Some(&result.path)
            || doc.version != result.version
            || !adds_cursor && cursor != asked.at
        {
            return;
        }
        let places = Rc::new(Places::new(result.links, result.best, result.texts));
        let Asked {
            way, mut before, ..
        } = asked;
        let kind = way.kind;
        let setting = |key| self.settings.at(doc.path.as_deref(), key, doc.language());
        let (several, other) = kind.settings();
        let several = Several::parse(setting(several).as_str());
        let other = self::way(setting(other).as_str().unwrap_or(kind.other()));
        if places.list.is_empty() && !asked.find {
            if !way.quiet {
                self.message("info", kind.nothing(result.word.as_deref()), cx);
            }
            return;
        }
        if adds_cursor {
            self.set_selection(self.active, asked.at, asked.at, cx);
        }
        if places.list.len() == 1
            && (places.at(diff::sides::subject(&result.path), asked.at)).is_some()
            && let Some(other) = other
            && !before.contains(&other.id)
        {
            before.push(way.id);
            self.ask_places_in(window, other, before, Some(asked.at), cx);
            return;
        }
        if asked.find {
            self.toggle_peek(kind.title(), places, false, w, cx);
            return;
        }
        let shown = Shown {
            title: kind.title(),
            window,
            several,
            side: way.side,
            peek: way.peek,
            places: &places,
        };
        self.show_places(shown, w, cx);
    }

    /// Show the places that an extension passes along with a position.
    pub(super) fn show_locations(
        &mut self,
        event: host::ShowLocations,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.go_to_origin(&event.path, event.position, w, cx) {
            return false;
        }
        let places = Rc::new(Places::new(event.links, event.best, event.texts));
        if places.list.is_empty() {
            if let Some(text) = event.no_results {
                self.message("info", text, cx);
            }
            return true;
        }
        let language = self.tabs[self.active].text().map_or("", Document::language);
        let several = event.multiple.as_deref().or_else(|| {
            let (key, _) = Kind::References.settings();
            self.settings.at(Some(&event.path), key, language).as_str()
        });
        let shown = Shown {
            title: "Locations",
            window: None,
            several: Several::parse(several),
            side: false,
            peek: event.peek,
            places: &places,
        };
        self.show_places(shown, w, cx);
        true
    }

    fn go_to_origin(
        &mut self,
        path: &Path,
        at: Pos,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.active_key() != Some(path) {
            self.keep_origin(path, cx);
            let placement = host::Placement {
                preview: Some(true),
                ..Default::default()
            };
            self.open_file_as(path, None, false, placement, w, cx);
        }
        if self.active_key() != Some(path) {
            return false;
        }
        self.set_selection(self.active, at, at, cx);
        if let Some(editor) = self.tabs[self.active].text_editor() {
            editor.update(cx, scrolling::center);
        }
        true
    }

    fn show_places(&mut self, shown: Shown, w: &mut Window, cx: &mut Context<Self>) {
        let places = shown.places;
        let many = places.list.len() > 1;
        if let Some(window) = shown.window {
            return self.show_places_of(window, &shown, w, cx);
        }
        if shown.peek || (many && shown.several == Several::Peek) {
            self.toggle_peek(shown.title, places.clone(), shown.peek, w, cx);
            return;
        }
        let peek = many && shown.several == Several::GoAndPeek;
        let to = &places.list[places.best];
        if !self.open_place(to, (to.start, to.start), shown.side, w, cx) {
            return;
        }
        if peek {
            self.toggle_peek(shown.title, places.clone(), false, w, cx);
        } else {
            self.flash(to, cx);
        }
        self.end_symbols(cx);
        if many && shown.several == Several::Go {
            self.goto.walk = Some(Walk {
                places: places.clone(),
                at: places.best,
            });
            self.show_symbol(w, cx);
        }
    }

    /// A window has no room for a view with places. The main one lists them.
    fn show_places_of(
        &mut self,
        window: u64,
        shown: &Shown,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let places = shown.places;
        if shown.peek || places.list.len() > 1 && shown.several == Several::Peek {
            crate::workbench::front::bring(w, cx);
            return self.pick_place(shown.title, places, w, cx);
        }
        let to = &places.list[places.best];
        let doc = self.window_cursor(window, cx);
        if doc.is_some_and(|(doc, _)| doc.key() == Some(&to.path)) {
            return self.reveal_in_window(window, to.start, cx);
        }
        crate::workbench::front::bring(w, cx);
        if self.open_place(to, (to.start, to.start), false, w, cx) {
            self.flash(to, cx);
        }
    }

    pub(super) fn pick_place(
        &mut self,
        title: &str,
        places: &Places,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let picker = Picker::Locations {
            targets: places.list.clone(),
            references: title == Kind::References.title(),
        };
        self.pick(picker, w, cx);
    }

    /// The file that the user comes from stays open. The one that they only
    /// look at makes room for the next.
    fn keep_origin(&mut self, next: &Path, cx: &mut Context<Self>) {
        let key = "workbench.editor.enablePreviewFromCodeNavigation";
        if self.active_key() != Some(next) && self.settings.get(key, "") != true {
            self.keep_preview(self.active, cx);
        }
    }

    /// Open the file of a place and select something in it.
    pub(super) fn open_place(
        &mut self,
        place: &Target,
        (anchor, at): (Pos, Pos),
        side: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !side && self.reveal_compared(&place.path, at, cx) {
            return true;
        }
        if !side {
            self.keep_origin(&place.path, cx);
        }
        let placement = host::Placement {
            column: side.then_some(-2),
            preview: Some(true),
            ..Default::default()
        };
        let start = Some(place.start);
        let opened = self
            .open_file_as(&place.path, start, false, placement, w, cx)
            .is_some()
            && self.active_key() == Some(place.path.as_path());
        if opened {
            self.jump(anchor, at, cx);
            self.reveal_moved(self.active, at, cx);
        }
        opened
    }

    /// Point out for a moment where a command has led.
    fn flash(&mut self, place: &Target, cx: &mut Context<Self>) {
        let tab = self.tabs.get(self.active);
        let Some(editor) = tab.and_then(Tab::text_editor).cloned() else {
            return;
        };
        let color = theme::mark(cx, "editor.symbolHighlightBackground", 0x55);
        let marks = editor.update(cx, |state, cx| {
            let range = place.start.byte(state.text())..place.end.byte(state.text());
            let mark = RangeDecoration::new(range)
                .with_style(RangeDecorationStyle::Fill)
                .with_color(rgba(color).into());
            state.create_range_decorations_collection(vec![mark], cx)
        });
        let task = cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(350))
                .await;
            let _ = this.update(cx, |app, cx| app.end_flash(cx));
        });
        self.end_flash(cx);
        self.goto.flash = Some((marks, task));
    }

    fn end_flash(&mut self, cx: &mut Context<Self>) {
        if let Some((marks, _)) = self.goto.flash.take() {
            marks.dispose(cx);
        }
    }

    fn go_to_next_symbol(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(walk) = &mut self.goto.walk else {
            return;
        };
        walk.at = walk.places.step(walk.at, false);
        let place = walk.places.list[walk.at].clone();
        self.open_place(&place, (place.start, place.start), false, w, cx);
        self.show_symbol(w, cx);
    }

    fn show_symbol(&mut self, w: &Window, cx: &mut Context<Self>) {
        let Some(walk) = &self.goto.walk else {
            return;
        };
        let mut text = format!("Symbol {} of {}", walk.at + 1, walk.places.list.len());
        if let Some(key) = self.list_key(NEXT, ["f12"].into_iter(), w, cx) {
            text.push_str(&format!(", {key} for next"));
        }
        self.symbol_status(text);
        cx.notify();
    }

    fn symbol_status(&mut self, text: String) {
        self.update_status(host::StatusEntry {
            spoken: None,
            id: STATUS.into(),
            text,
            parts: vec![],
            command: None,
            tooltip: None,
            asks: false,
            color: None,
            background: None,
            left: true,
            priority: -999.,
            secondary: 0,
            revision: 0,
        });
    }

    fn end_symbols(&mut self, cx: &mut Context<Self>) {
        if self.goto.walk.take().is_some() {
            self.symbol_status(String::new());
            cx.notify();
        }
    }

    pub(super) fn has_symbols(&self) -> bool {
        self.goto.walk.is_some()
    }

    /// F12 finds something new once the cursor has left the last place.
    pub(super) fn sync_symbols(&mut self, cx: &mut Context<Self>) {
        let Some(walk) = &self.goto.walk else {
            return;
        };
        let Some(editor) = self.tabs.get(self.active).and_then(Tab::text_editor) else {
            return;
        };
        let state = editor.read(cx);
        let at = Pos::at(state.text(), state.cursor());
        let is_there = self
            .active_key()
            .is_some_and(|path| walk.places.at(path, at).is_some());
        if !is_there {
            self.end_symbols(cx);
        }
    }
}

impl Places {
    pub(super) fn new(
        links: Vec<lsp_types::LocationLink>,
        best: usize,
        texts: std::collections::HashMap<PathBuf, String>,
    ) -> Self {
        let list: Vec<_> = links.into_iter().filter_map(language::target).collect();
        Self {
            best: best.min(list.len().saturating_sub(1)),
            list,
            texts: (texts.into_iter())
                .map(|(key, text)| (key, text.replace("\r\n", "\n").into()))
                .collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_way_is_a_command_and_can_be_an_alternative() {
        for (id, name, ..) in WAYS {
            assert!(COMMANDS.iter().any(|command| command.0 == id), "{id}");
            assert_eq!(way(name).unwrap().id, id);
            assert_eq!(menus::native_id(name).unwrap_or(name), id);
        }
        assert_eq!(way(Kind::Definition.other()), way("references"));
        assert_eq!(way(Kind::References.other()), None);
        assert_eq!(way("editor.action.rename"), None);
        assert!(handles(NEXT) && handles(CANCEL) && !handles("hover"));
    }

    #[test]
    fn unknown_values_peek() {
        assert_eq!(Several::parse(Some("goto")), Several::Go);
        assert_eq!(Several::parse(Some("gotoAndPeek")), Several::GoAndPeek);
        assert_eq!(Several::parse(Some("other")), Several::Peek);
        assert_eq!(Several::parse(None), Several::Peek);
    }

    #[test]
    fn messages_name_the_word() {
        assert_eq!(
            Kind::TypeDefinition.nothing(Some("name")),
            "No type definition found for 'name'"
        );
        assert_eq!(Kind::References.nothing(None), "No references found");
    }
}
