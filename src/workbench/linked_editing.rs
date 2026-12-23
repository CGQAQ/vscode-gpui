//! Changes a name together with those that belong to it, such as the name in
//! the closing tag. The rules are those of `linkedEditing.ts` in Code - OSS.
use super::*;
use crate::pattern::Pattern;
use document::{Tracked, splice};
use gpui::{App, EntityId};
use gpui_kit::component::input::{Redo, Undo};
use std::{
    collections::VecDeque,
    hash::{DefaultHasher, Hash, Hasher},
    ops::Range,
};
use unicode_segmentation::UnicodeSegmentation;

pub const START: &str = "editor.action.linkedEditing";
pub(super) const CANCEL: &str = "cancelLinkedEditingInput";

/// How long the cursor stays somewhere before its name counts.
const PAUSE: Duration = Duration::from_millis(50);
/// More names than these have nothing to do with a tag.
const MOST_NAMES: usize = 512;

/// The keys that stop it while there are names.
pub(super) const KEYS: [(&str, &str); 2] = [(CANCEL, "escape"), (CANCEL, "shift-escape")];

#[derive(Default)]
pub(super) struct LinkedEditing {
    /// Some extension knows such names.
    pub enabled: bool,
    session: u64,
    timer: Option<Task<()>>,
    asked: Option<Asked>,
    names: Option<Names>,
    typing: Option<Typing>,
    runs: Runs,
    /// The other names are being changed right now.
    copying: bool,
}

fn compile(source: &host::PatternSource) -> Option<Pattern> {
    match source {
        host::PatternSource::Plain(source) => Pattern::new(source, ""),
        host::PatternSource::Flags(source, flags) => Pattern::new(source, flags),
    }
}

/// The place that the last question was about.
struct Asked {
    editor: EntityId,
    version: u64,
    at: usize,
    /// None once there is an answer.
    session: Option<u64>,
    by_command: bool,
}

/// Names that change together.
struct Names {
    editor: EntityId,
    /// The first one has the cursor.
    places: Vec<Range<usize>>,
    word: Option<Pattern>,
    /// They stay linked until the cursor leaves them, whatever the settings are.
    by_command: bool,
}

fn holds(place: &Range<usize>, at: usize) -> bool {
    place.start <= at && at <= place.end
}

/// Names that touch each other cannot grow on their own.
fn are_apart(places: &[Range<usize>]) -> bool {
    let mut places = places.iter().collect::<Vec<_>>();
    places.sort_by_key(|place| place.start);
    places.windows(2).all(|pair| pair[0].end < pair[1].start)
}

impl Names {
    /// Follow an edit. False if it did not change the name with the cursor.
    fn follow(&mut self, edits: &Tracked) -> bool {
        let Some(first) = self.places.first().cloned() else {
            return false;
        };
        for place in &mut self.places {
            // A name grows with text that is added at its edges.
            let start = edits.place(place.start, true);
            *place = start..edits.place(place.end, false).max(start);
        }
        edits
            .iter()
            .all(|edit| edit.old.start <= first.end && first.start <= edit.old.end)
    }

    /// What gives every name the text of the first one. None if that is not a
    /// name any more.
    fn copies(
        &self,
        text: &str,
        is_word: impl FnOnce(&str) -> bool,
    ) -> Option<Vec<(Range<usize>, String)>> {
        let (first, others) = self.places.split_first()?;
        let name = text.get(first.clone())?;
        if name.contains('\n') || !is_word(name) || !are_apart(&self.places) {
            return None;
        }
        let mut edits = Vec::new();
        for place in others {
            let old = text.get(place.clone())?;
            if old != name {
                let (range, new) = splice(old, name);
                let range = place.start + range.start..place.start + range.end;
                edits.push((range, name[new].to_owned()));
            }
        }
        edits.sort_by_key(|(range, _)| range.start);
        Some(edits)
    }
}

/// Enough of a text to recognize it.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Print(usize, u64);

impl Print {
    fn new(text: &str) -> Self {
        let mut hasher = DefaultHasher::new();
        text.hash(&mut hasher);
        Self(text.len(), hasher.finish())
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    /// One letter.
    Typed,
    Deleted,
    /// Text that came in one piece, such as a suggestion.
    Added,
}

/// A change of the first name that the others do not have yet.
struct Typing {
    before: Print,
    kind: Kind,
    /// Where it starts and ends in the text before it.
    old: Range<usize>,
    /// It took the place of other text.
    replaces: bool,
}

/// The texts that a name went through while it was typed or deleted. They are
/// one step to undo, though the editor has made several.
struct Run {
    editor: EntityId,
    kind: Kind,
    texts: Vec<Print>,
    caret: usize,
}

#[derive(Default)]
struct Runs {
    all: VecDeque<Run>,
    /// Nothing else has changed since the latest of them.
    goes_on: bool,
}

impl Runs {
    const MOST: usize = 200;

    fn add(&mut self, editor: EntityId, typing: &Typing, after: [Print; 2], caret: usize) {
        let is_next = std::mem::replace(&mut self.goes_on, true);
        let goes_on = |run: &&mut Run| {
            is_next
                && run.editor == editor
                && run.kind == typing.kind
                && typing.kind != Kind::Added
                && !typing.replaces
                && run.texts.last() == Some(&typing.before)
                && holds(&typing.old, run.caret)
        };
        if let Some(run) = self.all.front_mut().filter(goes_on) {
            run.texts.extend(after);
            run.caret = caret;
            return;
        }
        self.all.truncate(Self::MOST - 1);
        self.all.push_front(Run {
            editor,
            kind: typing.kind,
            texts: [typing.before].into_iter().chain(after).collect(),
            caret,
        });
    }

    /// The texts after which undoing or redoing goes on.
    fn between(&self, editor: EntityId, text: Print, undo: bool) -> Vec<Print> {
        let runs = self.all.iter().filter(|run| run.editor == editor);
        let next = runs.filter_map(|run| {
            let at = run.texts.iter().position(|print| *print == text)?;
            let next = if undo { at.checked_sub(1)? } else { at + 1 };
            // The first and the last text are where a step ends.
            let is_end = next == 0 || next + 1 >= run.texts.len();
            (!is_end).then(|| run.texts[next])
        });
        next.collect()
    }
}

/// The cursor of the active editor.
struct Place {
    editor: Entity<EditorState>,
    path: PathBuf,
    version: u64,
    at: usize,
    position: Pos,
}

impl Workbench {
    /// The file in front, unless it is in another window or in an editor of an
    /// extension.
    fn linking_doc(&self) -> Option<&Document> {
        match self.tabs.get(self.active)? {
            Tab::Doc(doc) if !self.detached_tab(self.active) => Some(doc),
            _ => None,
        }
    }

    fn linked_place(&self, cx: &App) -> Option<Place> {
        let doc = self.linking_doc()?;
        let state = doc.editor.read(cx);
        if state.selections().len() != 1 || state.is_composing() || !state.is_editable() {
            return None;
        }
        Some(Place {
            editor: doc.editor.clone(),
            path: doc.path.clone()?,
            version: doc.version,
            at: state.cursor(),
            position: doc.current_selection(cx).1,
        })
    }

    fn links_names(&self) -> bool {
        let doc = self.linking_doc().filter(|_| self.linked_editing.enabled);
        doc.is_some_and(|doc| {
            // The second one is an older name of the first.
            ["editor.linkedEditing", "editor.renameOnType"]
                .into_iter()
                .any(|key| self.settings.at(doc.path.as_deref(), key, doc.language()) == true)
        })
    }

    /// The names that an editor marks.
    pub(super) fn linked_names(&self, editor: &Entity<EditorState>) -> &[Range<usize>] {
        let names = self.linked_editing.names.as_ref();
        names
            .filter(|names| names.editor == editor.entity_id())
            .map_or(&[], |names| &names.places)
    }

    pub(super) fn unlink_names(&mut self, cx: &mut Context<Self>) {
        let state = &mut self.linked_editing;
        state.timer = None;
        state.typing = None;
        let session = state.asked.as_mut().and_then(|asked| asked.session.take());
        if state.names.take().is_some() {
            cx.notify();
        }
        if let Some(session) = session {
            self.linked_editing.asked = None;
            self.send(json!({"type":"dismissLinkedEditing","session":session}));
        }
    }

    /// Another editor, other settings or another extension.
    pub(super) fn relink_names(&mut self, cx: &mut Context<Self>) {
        self.unlink_names(cx);
        self.linked_editing.asked = None;
        self.follow_names(cx);
    }

    /// The settings have changed. What the command has linked stays.
    pub(super) fn reset_names(&mut self, cx: &mut Context<Self>) {
        let state = &self.linked_editing;
        let is_asking = |asked: &Asked| asked.by_command && asked.session.is_some();
        if !state.names.as_ref().is_some_and(|names| names.by_command)
            && !state.asked.as_ref().is_some_and(is_asking)
        {
            self.relink_names(cx);
        }
    }

    /// Look at the cursor once it rests.
    pub(super) fn follow_names(&mut self, cx: &mut Context<Self>) {
        if self.linked_editing.names.is_none() && !self.links_names() {
            self.linked_editing.timer = None;
            return;
        }
        self.linked_editing.timer = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(PAUSE).await;
            let _ = this.update(cx, |app, cx| app.find_names(cx));
        }));
    }

    fn find_names(&mut self, cx: &mut Context<Self>) {
        self.linked_editing.timer = None;
        let Some(place) = self.linked_place(cx) else {
            // What an input method shows says nothing yet.
            let doc = self.linking_doc();
            if !doc.is_some_and(|doc| doc.editor.read(cx).is_composing()) {
                self.unlink_names(cx);
            }
            return;
        };
        let editor = place.editor.entity_id();
        let names = self.linked_editing.names.as_ref();
        let names = names.filter(|names| names.editor == editor);
        let is_inside = names.is_some_and(|names| holds(&names.places[0], place.at));
        let by_command = is_inside && names.is_some_and(|names| names.by_command);
        let asked = self.linked_editing.asked.as_ref();
        let asked = asked.filter(|asked| asked.editor == editor);
        let is_same = asked.is_some_and(|asked| asked.at == place.at);
        let is_current = asked.is_some_and(|asked| asked.version == place.version);
        if is_current && (is_same || is_inside) {
            return;
        }
        if !is_same && !is_inside {
            self.unlink_names(cx);
        }
        if by_command || self.links_names() {
            self.ask_for_names(place, by_command);
        } else if !is_inside {
            self.unlink_names(cx);
        }
    }

    fn ask_for_names(&mut self, place: Place, by_command: bool) {
        self.linked_editing.session += 1;
        let session = self.linked_editing.session;
        self.linked_editing.asked = Some(Asked {
            editor: place.editor.entity_id(),
            version: place.version,
            at: place.at,
            session: Some(session),
            by_command,
        });
        self.send(
            json!({"type":"linkedEditing","session":session,"path":place.path,
            "version":place.version,"position":place.position}),
        );
    }

    /// Link the names at the cursor, also if the settings leave it to this
    /// command.
    pub(super) fn link_names(&mut self, cx: &mut Context<Self>) {
        let place = self.linked_place(cx).filter(|_| self.host.is_some());
        let Some(place) = place else {
            let text = "Open a saved file with a matching language extension first.";
            return self.message("info", text, cx);
        };
        self.linked_editing.timer = None;
        let is_inside = |name: &Range<usize>| holds(name, place.at);
        if !self
            .linked_names(&place.editor)
            .first()
            .is_some_and(is_inside)
        {
            self.unlink_names(cx);
        }
        self.ask_for_names(place, true);
    }

    pub(super) fn receive_names(&mut self, reply: host::LinkedNames, cx: &mut Context<Self>) {
        let asked = self.linked_editing.asked.as_mut();
        let Some(asked) = asked.filter(|asked| asked.session == Some(reply.session)) else {
            return;
        };
        asked.session = None;
        let (editor, version, at) = (asked.editor, asked.version, asked.at);
        let by_command = asked.by_command;
        let doc = self.linking_doc();
        let doc = doc.filter(|doc| doc.editor.entity_id() == editor && doc.version == version);
        let Some(doc) = doc else {
            // The next question is on its way.
            return;
        };
        let text = doc.editor.read(cx).text();
        let place = |range: &host::TextRange| range.start.byte(text)..range.end.byte(text);
        let mut places = reply.ranges.iter().map(place).collect::<Vec<_>>();
        let found = places.iter().position(|place| holds(place, at));
        let count = places.len();
        let fits = (2..=MOST_NAMES).contains(&count)
            && places.iter().all(|place| place.start <= place.end)
            && are_apart(&places);
        let Some(found) = found.filter(|_| fits) else {
            let is_first = self.linked_editing.names.is_none();
            self.unlink_names(cx);
            if by_command && is_first {
                self.message("info", "No linked ranges at this position.", cx);
            }
            return;
        };
        let first = places.remove(found);
        places.insert(0, first);
        let word = reply.word.as_ref().and_then(compile);
        self.linked_editing.names = Some(Names {
            editor,
            places,
            word,
            by_command,
        });
        cx.notify();
    }

    /// The text of a document has changed. The other names follow after
    /// everything that belongs to this change.
    pub(super) fn names_edited(
        &mut self,
        ix: usize,
        old: &str,
        edits: &Tracked,
        is_replayed: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if ix != self.active || self.linked_editing.names.is_none() && !self.links_names() {
            self.linked_editing.runs.goes_on = false;
            return;
        }
        let Some(doc) = self.linking_doc() else {
            return;
        };
        let (editor, version, text) = (doc.editor.clone(), doc.version, doc.text.clone());
        let state = &mut self.linked_editing;
        let names = state.names.as_mut();
        let names = names.filter(|names| names.editor == editor.entity_id());
        let is_name = names.is_some_and(|names| names.follow(edits));
        if state.copying {
            return;
        }
        self.follow_names(cx);
        if !is_name || is_replayed {
            self.linked_editing.typing = None;
            self.linked_editing.runs.goes_on = false;
            return;
        }
        let asked = self.linked_editing.asked.as_mut();
        if let Some(session) = asked.and_then(|asked| {
            asked.version = version;
            // The answer would be about the text before this.
            asked.session.take()
        }) {
            self.send(json!({"type":"dismissLinkedEditing","session":session}));
        }
        if self.linked_editing.typing.is_none()
            && let Some((old_range, new)) = edits.cover()
        {
            self.linked_editing.typing = Some(Typing {
                before: Print::new(old),
                kind: match text[new.clone()].graphemes(true).count() {
                    0 => Kind::Deleted,
                    1 => Kind::Typed,
                    _ => Kind::Added,
                },
                replaces: !old_range.is_empty() && !new.is_empty(),
                old: old_range,
            });
        }
        cx.defer_in(w, move |app, w, cx| app.copy_name(&editor, w, cx));
    }

    /// Give the other names what was typed. Call this again after an input
    /// method is done.
    pub(super) fn copy_name(
        &mut self,
        editor: &Entity<EditorState>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.linked_editing.typing.is_none() || editor.read(cx).is_composing() {
            return;
        }
        let Some(typing) = self.linked_editing.typing.take() else {
            return;
        };
        let ix = self.editor_index(editor).filter(|ix| *ix == self.active);
        let names = self.linked_editing.names.as_ref();
        let names = names.filter(|names| names.editor == editor.entity_id());
        let (Some(ix), Some(names)) = (ix, names) else {
            return;
        };
        let Some(doc) = self.tabs[ix].doc() else {
            return;
        };
        let state = editor.read(cx);
        let carets = state.selections();
        if carets.len() != 1 || doc.text != state.value() {
            return;
        }
        let is_word = |name: &str| match &names.word {
            Some(word) => name.is_empty() || word.covers(name),
            None => self.language_rules.get(doc.language()).is_word(name),
        };
        let Some(edits) = names.copies(&doc.text, is_word) else {
            return self.unlink_names(cx);
        };
        if edits.is_empty() {
            return;
        }
        let typed = Print::new(&doc.text);
        let tracked = edits.iter().map(|(range, new)| (range.clone(), new.len()));
        let tracked = Tracked::new(tracked);
        let mut text = doc.text.to_string();
        for (range, new) in edits.iter().rev() {
            text.replace_range(range.clone(), new);
        }
        let carets = tracked.follow(&carets);
        let caret = carets[0].0.end;
        self.edit_text(
            editor,
            &tracked,
            &text,
            carets,
            tracked::Keep::Offset,
            w,
            cx,
        );
        self.linked_editing.copying = true;
        self.changed(ix, w, cx);
        self.linked_editing.copying = false;
        let after = [typed, Print::new(&text)];
        let id = editor.entity_id();
        self.linked_editing.runs.add(id, &typing, after, caret);
    }

    /// Call this before an editor undoes or redoes a step. It goes on while it
    /// is inside of a name that was typed.
    pub(super) fn replay_names(
        &self,
        editor: &Entity<EditorState>,
        undo: bool,
        w: &mut Window,
        cx: &mut App,
    ) {
        let id = editor.entity_id();
        let runs = &self.linked_editing.runs;
        if !runs.all.iter().any(|run| run.editor == id) {
            return;
        }
        let text = Print::new(&editor.read(cx).value());
        let between = runs.between(id, text, undo);
        if between.is_empty() {
            return;
        }
        let editor = editor.clone();
        w.defer(cx, move |w, cx| {
            if between.contains(&Print::new(&editor.read(cx).value())) {
                let focus = editor.focus_handle(cx);
                match undo {
                    true => focus.dispatch_action(&Undo, w, cx),
                    false => focus.dispatch_action(&Redo, w, cx),
                }
            }
        });
    }

    /// Escape is for the names, before it is for a list or a snippet.
    pub(super) fn names_key(
        &mut self,
        key: &gpui::Keystroke,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let held = key.modifiers;
        let is_escape = key.key == "escape"
            && !(held.control || held.alt || held.platform || held.function)
            && !w.has_pending_keystrokes();
        let has_names = || {
            self.linking_doc().is_some_and(|doc| {
                !self.linked_names(&doc.editor).is_empty()
                    && doc.editor.focus_handle(cx).is_focused(w)
                    && !doc.editor.read(cx).is_composing()
            })
        };
        if !is_escape || self.picker.is_some() || !has_names() || self.takes_key(CANCEL, key, w, cx)
        {
            return false;
        }
        self.unlink_names(cx);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Marks around names. The first one has the cursor.
    fn names(places: &[Range<usize>]) -> Names {
        Names {
            editor: EntityId::from(1),
            places: places.to_vec(),
            word: None,
            by_command: false,
        }
    }

    /// Edit a text and give the other names what the first one has.
    fn edit(text: &str, places: &[Range<usize>], range: Range<usize>, new: &str) -> Option<String> {
        let mut names = names(places);
        let edits = Tracked::new([(range.clone(), new.len())]);
        let mut text = text.to_owned();
        text.replace_range(range, new);
        if !names.follow(&edits) {
            return Some(text);
        }
        let word = Pattern::new(r"[\w:éèê-]+", "").unwrap();
        let is_word = |name: &str| name.is_empty() || word.covers(name);
        let copies = names.copies(&text, is_word)?;
        for (range, new) in copies.iter().rev() {
            text.replace_range(range.clone(), new);
        }
        Some(text)
    }

    #[test]
    fn every_name_gets_the_text_of_the_one_with_the_cursor() {
        let (text, places) = ("<div>a</div>", [1..4, 8..11]);
        let change = |range, new| edit(text, &places, range, new);
        assert_eq!(change(4..4, "s").unwrap(), "<divs>a</divs>");
        assert_eq!(change(1..1, "s").unwrap(), "<sdiv>a</sdiv>");
        assert_eq!(change(2..3, "").unwrap(), "<dv>a</dv>");
        assert_eq!(change(1..4, "").unwrap(), "<>a</>");
        assert_eq!(change(1..4, "é").unwrap(), "<é>a</é>".to_owned());
        // The same from the other side, and with more than two.
        let other = [8..11, 1..4];
        assert_eq!(edit(text, &other, 11..11, "s").unwrap(), "<divs>a</divs>");
        let three = [0..1, 2..3, 4..5];
        assert_eq!(edit("a a a", &three, 1..1, "b").unwrap(), "ab ab ab");
        // Nothing is left of the names, but they are still linked.
        assert_eq!(edit("<></>", &[1..1, 4..4], 1..1, "p").unwrap(), "<p></p>");
    }

    #[test]
    fn other_edits_and_other_characters_end_it() {
        let (text, places) = ("<div>a</div>", [1..4, 8..11]);
        assert_eq!(edit(text, &places, 5..6, "").unwrap(), "<div></div>");
        assert_eq!(edit(text, &places, 5..5, "b").unwrap(), "<div>ba</div>");
        assert_eq!(edit(text, &places, 4..4, " id"), None);
        assert_eq!(edit(text, &places, 4..4, "\n"), None);
        // A longer selection can take more than the name with it.
        assert_eq!(edit(text, &places, 3..5, "").unwrap(), "<dia</di>");
        assert!(!are_apart(&[0..3, 3..6]) && are_apart(&[4..6, 0..3]));
        assert!(names(&[0..1, 1..2]).copies("aa", |_| true).is_none());
    }

    #[test]
    fn one_undo_takes_back_everything_that_was_typed() {
        let print = |text: &str| Print::new(text);
        let typing = |before: &str, old: Range<usize>, replaces| Typing {
            before: print(before),
            kind: Kind::Typed,
            old,
            replaces,
        };
        let id = EntityId::from(1);
        let mut runs = Runs::default();
        runs.add(id, &typing("0", 4..4, false), [print("1"), print("2")], 5);
        runs.add(id, &typing("2", 5..5, false), [print("3"), print("4")], 6);
        assert_eq!(runs.all.len(), 1);
        let after = |text: &str, undo| runs.between(id, print(text), undo);
        assert_eq!(after("4", true), [print("3")]);
        assert_eq!(after("2", true), [print("1")]);
        assert_eq!(after("1", true), []);
        assert_eq!(after("0", false), [print("1")]);
        assert_eq!(after("3", false), []);
        assert_eq!(after("4", false), []);
        assert_eq!(runs.between(EntityId::from(2), print("4"), true), []);
        // Another place, a replaced name and another direction are new steps.
        runs.add(id, &typing("4", 9..9, false), [print("5"), print("6")], 10);
        runs.add(id, &typing("6", 1..10, true), [print("7"), print("8")], 2);
        let deleted = Typing {
            kind: Kind::Deleted,
            ..typing("8", 1..2, false)
        };
        runs.add(id, &deleted, [print("9"), print("a")], 1);
        assert_eq!(runs.all.len(), 4);
        // A suggestion has its own step, and so has what is typed after it.
        let added = Typing {
            kind: Kind::Added,
            ..typing("a", 1..1, false)
        };
        runs.add(id, &added, [print("b"), print("c")], 5);
        runs.add(id, &typing("c", 5..5, false), [print("d"), print("e")], 6);
        assert_eq!(runs.all.len(), 6);
        // Something else has changed, though the text is the same again.
        runs.goes_on = false;
        runs.add(id, &typing("e", 6..6, false), [print("f"), print("g")], 7);
        assert_eq!(runs.all.len(), 7);
    }
}
