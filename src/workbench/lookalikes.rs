//! Boxes around characters that look like others, that nobody can see, or
//! that source code rarely has.
mod characters;
mod menu;
mod scan;
use super::*;
use brackets::text_kinds::{self, Inside};
use gpui::{App, EntityId, Subscription, WeakEntity, rgba};
use gpui_kit::component::input::{
    InputEditsEvent, RangeDecoration, RangeDecorationCollection, RangeDecorationStyle, Rope,
};
pub(super) use menu::{CHOOSE, Menu};
use scan::{Found, Reason, Rules, Scanner};
use std::{collections::HashMap, ops::Range};
use text_watch::Doubt;

const NOT_ASCII: &str = "editor.unicodeHighlight.nonBasicASCII";
const AMBIGUOUS: &str = "editor.unicodeHighlight.ambiguousCharacters";
const INVISIBLE: &str = "editor.unicodeHighlight.invisibleCharacters";
const COMMENTS: &str = "editor.unicodeHighlight.includeComments";
const STRINGS: &str = "editor.unicodeHighlight.includeStrings";
const LETTERS: &str = "editor.unicodeHighlight.allowedCharacters";
const LANGUAGES: &str = "editor.unicodeHighlight.allowedLocales";

/// Typing goes on before the text is read again.
const WAIT: Duration = Duration::from_millis(250);

pub(super) fn handles(id: &str) -> bool {
    id.starts_with("editor.action.unicodeHighlight.")
}

/// What the settings ask for in one editor.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Setup {
    rules: Rules,
    comments: bool,
    strings: bool,
    language: String,
    syntax: Option<host::CommentSyntax>,
}

impl settings::Settings {
    fn lookalikes(
        &self,
        path: Option<&Path>,
        language: &str,
        is_trusted: bool,
        locale: &str,
    ) -> Setup {
        let is_on = |key, usual| match self.at(path, key, language) {
            Value::Bool(on) => *on,
            Value::String(when) if when == "inUntrustedWorkspace" => !is_trusted,
            _ => usual,
        };
        let system = characters::language(locale);
        let allowed = self.allowed(path, LANGUAGES, language, &["_os", "_vscode"]);
        // The window itself is in English, which has no letters of its own.
        let languages = allowed.into_iter().filter_map(|name| match &*name {
            "_os" => system.map(str::to_owned),
            _ => Some(name),
        });
        let letters = self.allowed(path, LETTERS, language, &[]);
        Setup {
            rules: Rules {
                not_ascii: is_on(NOT_ASCII, !is_trusted),
                ambiguous: is_on(AMBIGUOUS, true),
                invisible: is_on(INVISIBLE, true),
                allowed: letters
                    .iter()
                    .filter_map(|text| text.chars().next())
                    .collect(),
                languages: languages.collect(),
            },
            comments: is_on(COMMENTS, !is_trusted),
            strings: is_on(STRINGS, true),
            language: language.to_owned(),
            syntax: None,
        }
    }

    /// The names that an object setting turns on.
    fn allowed(
        &self,
        path: Option<&Path>,
        key: &str,
        language: &str,
        usual: &[&str],
    ) -> Vec<String> {
        let usual = usual.iter().map(|name| ((*name).to_owned(), json!(true)));
        let mut all: serde_json::Map<_, _> = usual.collect();
        all.extend(self.merged(path, key));
        if let Some(own) = self.at(path, key, language).as_object() {
            all.extend(own.clone());
        }
        let on = all.into_iter().filter(|(_, value)| *value == true);
        on.map(|(name, _)| name).collect()
    }
}

/// The kind of character that a document has too many of.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Crowd {
    NotAscii,
    Ambiguous,
    Invisible,
}

impl Crowd {
    fn of(found: &Found) -> Self {
        let most = found.not_ascii.max(found.ambiguous).max(found.invisible);
        if found.not_ascii == most {
            Self::NotAscii
        } else if found.ambiguous == most {
            Self::Ambiguous
        } else {
            Self::Invisible
        }
    }

    pub fn message(self) -> &'static str {
        match self {
            Self::NotAscii => "This document contains many non-basic ASCII unicode characters",
            Self::Ambiguous => "This document contains many ambiguous unicode characters",
            Self::Invisible => "This document contains many invisible unicode characters",
        }
    }

    /// The name and the command of the link behind the message.
    pub fn link(self) -> (&'static str, &'static str) {
        match self {
            Self::NotAscii => ("Disable Non ASCII Highlight", menu::NO_NOT_ASCII),
            Self::Ambiguous => ("Disable Ambiguous Highlight", menu::NO_AMBIGUOUS),
            Self::Invisible => ("Disable Invisible Highlight", menu::NO_INVISIBLE),
        }
    }
}

/// What a document has.
#[derive(Debug, Default, PartialEq)]
struct Seen {
    ranges: Vec<Range<usize>>,
    /// The kind of text around each of them.
    places: Vec<Inside>,
    crowd: Option<Crowd>,
}

impl Setup {
    fn shows(&self, place: Inside) -> bool {
        match place {
            Inside::Comment => self.comments,
            Inside::String => self.strings,
            Inside::Code => true,
        }
    }

    fn read(&self, text: &Rope) -> Seen {
        let is_plain = |b: u8| scan::is_plain(char::from(b));
        if text.chunks().all(|chunk| chunk.bytes().all(is_plain)) {
            return Seen::default();
        }
        let text = text.to_string();
        let mut found = Found::default();
        Scanner::new(self.rules.clone()).scan(&text, 0, &mut found);
        if found.more {
            return Seen {
                crowd: Some(Crowd::of(&found)),
                ..Seen::default()
            };
        }
        let starts: Vec<_> = found.ranges.iter().map(|range| range.start).collect();
        let places = match starts.is_empty() {
            true => vec![],
            // Without an answer, everything counts as code.
            false => text_kinds::inside(&self.language, &text, &starts, self.syntax.as_ref())
                .unwrap_or_else(|| vec![Inside::Code; starts.len()]),
        };
        let shown = found.ranges.into_iter().zip(places);
        let (ranges, places) = shown.filter(|(_, place)| self.shows(*place)).unzip();
        Seen {
            ranges,
            places,
            crowd: None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Colors {
    border: u32,
    /// Nothing with a transparent color.
    fill: u32,
}

impl Colors {
    fn read(cx: &App) -> Self {
        let (dark, light) = match cx.global::<theme::Active>().kind.as_str() {
            "hcDark" | "hcLight" => (0xffd3_70ff, 0x8955_03ff),
            _ => (0xcca7_00ff, 0xbf88_03ff),
        };
        let border = theme::ink(cx, "editorWarning.foreground", dark, light);
        let fill = theme::ink(cx, "editorWarning.background", 0, 0);
        Self {
            border: theme::ink(cx, "editorUnicodeHighlight.border", border, border),
            fill: theme::ink(cx, "editorUnicodeHighlight.background", fill, fill),
        }
    }
}

/// Unusual characters of one editor.
pub struct Marks {
    editor: WeakEntity<EditorState>,
    text: Rope,
    /// None until the first look at the text.
    setup: Option<Setup>,
    colors: Colors,
    frames: RangeDecorationCollection,
    fills: RangeDecorationCollection,
    places: Vec<Inside>,
    crowd: Option<Crowd>,
    /// Somebody closed the bar about the crowd.
    is_closed: bool,
    is_edited: bool,
    /// The editor could have another text without an edit.
    doubt: Doubt,
    reading: Option<Task<()>>,
    _changes: [Subscription; 2],
}

impl Marks {
    fn new(editor: &Entity<EditorState>, cx: &mut Context<Self>) -> Self {
        let mut layer = || {
            editor.update(cx, |state, cx| {
                state.create_range_decorations_collection(vec![], cx)
            })
        };
        let (fills, frames) = (layer(), layer());
        Self {
            editor: editor.downgrade(),
            text: editor.read(cx).text().clone(),
            setup: None,
            colors: Colors::default(),
            frames,
            fills,
            places: vec![],
            crowd: None,
            is_closed: false,
            is_edited: false,
            doubt: Doubt::None,
            reading: None,
            _changes: [
                cx.subscribe(editor, |this, _, _: &InputEditsEvent, _| {
                    this.is_edited = true
                }),
                cx.observe(editor, |this, editor, cx| this.doubt.note(editor.read(cx))),
            ],
        }
    }

    fn is_old(&self, cx: &App) -> bool {
        let editor = self.editor.upgrade();
        editor.is_some_and(|editor| {
            self.is_edited || self.doubt.is_right(editor.read(cx).text(), &self.text)
        })
    }

    /// Follow the text and the theme before the editor draws.
    pub fn sync(&mut self, cx: &mut Context<Self>) {
        if self.is_old(cx)
            && let Some(editor) = self.editor.upgrade()
        {
            self.text = editor.read(cx).text().clone();
            self.read(cx);
        }
        self.is_edited = false;
        self.doubt = Doubt::None;
        let colors = Colors::read(cx);
        if self.colors != colors {
            self.colors = colors;
            self.paint(self.frames.get_ranges(cx), cx);
        }
    }

    fn read(&mut self, cx: &mut Context<Self>) {
        let Some(setup) = self.setup.clone() else {
            return;
        };
        if !setup.rules.finds_any() {
            self.reading = None;
            return self.show(Seen::default(), cx);
        }
        let text = self.text.clone();
        self.reading = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(WAIT).await;
            let work = cx.background_spawn(async move { setup.read(&text) });
            let seen = work.await;
            let _ = this.update(cx, |this, cx| {
                // The next frame reads the newer text.
                if !this.is_old(cx) {
                    this.show(seen, cx);
                }
            });
        }));
    }

    fn show(&mut self, seen: Seen, cx: &mut Context<Self>) {
        if self.crowd != seen.crowd {
            self.crowd = seen.crowd;
            cx.notify();
        }
        self.places = seen.places;
        if self.frames.get_ranges(cx) != seen.ranges {
            self.paint(seen.ranges, cx);
        }
    }

    fn paint(&self, ranges: Vec<Range<usize>>, cx: &mut App) {
        let style = |style, color: u32| {
            let mark = move |range: &Range<usize>| {
                let mark = RangeDecoration::new(range.clone()).with_style(style);
                mark.with_color(rgba(color).into())
            };
            ranges.iter().map(mark).collect::<Vec<_>>()
        };
        let fills = match self.colors.fill & 0xff {
            0 => vec![],
            _ => style(RangeDecorationStyle::Fill, self.colors.fill),
        };
        let frames = style(RangeDecorationStyle::Frame, self.colors.border);
        self.fills.set(fills, cx);
        self.frames.set(frames, cx);
    }

    /// The bar above the text, unless it is closed.
    pub fn crowd(&self) -> Option<Crowd> {
        self.crowd.filter(|_| !self.is_closed)
    }

    pub fn close(&mut self, cx: &mut Context<Self>) {
        self.is_closed = true;
        cx.notify();
    }

    #[cfg(feature = "smoke")]
    pub fn boxes(&self, cx: &App) -> Vec<Range<usize>> {
        self.frames.get_ranges(cx)
    }

    /// The characters with a box that touch a place, each one once.
    fn at(&self, anchor: &Range<usize>, cx: &App) -> Vec<Mark> {
        let (Some(editor), Some(setup)) = (self.editor.upgrade(), &self.setup) else {
            return vec![];
        };
        let ranges = self.frames.get_ranges(cx);
        let near = ranges
            .iter()
            .enumerate()
            .filter(|(_, range)| range.start <= anchor.end && range.end >= anchor.start);
        let mut near = near.peekable();
        if near.peek().is_none() {
            return vec![];
        }
        let text = editor.read(cx).text();
        let scanner = Scanner::new(setup.rules.clone());
        let mut marks: Vec<Mark> = vec![];
        for (index, range) in near {
            let Some(letter) = text.slice(range.clone()).chars().next() else {
                continue;
            };
            if marks.iter().any(|mark| mark.letter == letter) {
                continue;
            }
            // Typing has not changed the number of boxes in most cases.
            let place = self
                .places
                .get(index)
                .filter(|_| self.places.len() == ranges.len());
            marks.extend(scanner.reason(letter).map(|reason| Mark {
                letter,
                reason,
                place: place.copied().unwrap_or_default(),
                range: range.clone(),
            }));
        }
        marks
    }
}

/// A character that a hover or a list of choices is about.
#[derive(Clone, Debug, PartialEq)]
struct Mark {
    letter: char,
    reason: Reason,
    place: Inside,
    range: Range<usize>,
}

/// The number of a character, and the character if it has a shape.
fn named(letter: char, quote: &str) -> String {
    let number = format!("U+{:04x}", u32::from(letter));
    if characters::is_invisible(letter) {
        return format!("{quote}{number}{quote}");
    }
    let shape = match letter {
        '`' if quote == "`" => "`` ` ``".into(),
        _ => format!("{quote}{letter}{quote}"),
    };
    format!("{quote}{number}{quote} \"{shape}\"")
}

impl Mark {
    fn explanation(&self) -> String {
        let letter = named(self.letter, "`");
        match self.reason {
            Reason::Ambiguous(twin) if twin.is_ascii() => format!(
                "The character {letter} could be confused with the ASCII character {}, which is more common in source code.",
                named(twin, "`")
            ),
            Reason::Ambiguous(twin) => format!(
                "The character {letter} could be confused with the character {}, which is more common in source code.",
                named(twin, "`")
            ),
            Reason::Invisible => format!("The character {letter} is invisible."),
            Reason::NotAscii => format!("The character {letter} is not a basic ASCII character."),
        }
    }

    /// The link that opens the choices for this character.
    fn link(&self) -> String {
        let args = json!({
            "codePoint": u32::from(self.letter),
            "inComment": self.place == Inside::Comment,
            "inString": self.place == Inside::String,
        });
        let args = args.to_string();
        let args: String = url::form_urlencoded::byte_serialize(args.as_bytes()).collect();
        format!(
            "[Adjust settings](command:{}?{args} \"{}\")",
            CHOOSE,
            Menu::TITLE
        )
    }
}

/// A sentence about a character, for a hover.
#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    pub range: Range<usize>,
    pub text: String,
    /// Opens ways to leave the character out.
    pub link: String,
}

/// Unusual characters of every open editor.
#[derive(Default)]
pub struct Store {
    editors: HashMap<EntityId, Entity<Marks>>,
    shown: Vec<EntityId>,
    /// The language of the system, once the extension host has told it.
    pub locale: String,
}

impl Store {
    pub fn of(&self, editor: EntityId) -> Option<&Entity<Marks>> {
        self.editors.get(&editor)
    }
}

impl Workbench {
    /// The editors on the screen with their files and languages.
    pub(super) fn shown_editors(&self) -> Vec<(Entity<EditorState>, Option<PathBuf>, String)> {
        let mut shown = vec![];
        for group in 0..self.groups.len() {
            let selected = self.groups.showing(group);
            let Some(tab) = selected.and_then(|index| self.tabs.get(index)) else {
                continue;
            };
            let mut add = |editor: &Entity<EditorState>, path: Option<&Path>, language: &str| {
                shown.push((
                    editor.clone(),
                    path.map(Path::to_owned),
                    language.to_owned(),
                ));
            };
            let other = selected.and_then(|index| self.other_half(index));
            if let Some((editor, path, language)) = other {
                add(editor, path, language);
            }
            match tab {
                Tab::Linked(view) => add(&view.editor, view.path.as_deref(), &view.language),
                Tab::Virtual(doc) => add(&doc.editor, None, &doc.language),
                Tab::Notebook(book) | Tab::Twin(book) => {
                    for (editor, language) in book.code() {
                        add(editor, None, language);
                    }
                }
                _ => {
                    if let Some(doc) = tab.doc() {
                        add(&doc.editor, doc.path.as_deref(), doc.language());
                    }
                }
            }
        }
        shown
    }

    pub(super) fn sync_lookalikes(&mut self, cx: &mut Context<Self>) {
        let is_open = |item: &Entity<Marks>| item.read(cx).editor.upgrade().is_some();
        self.lookalikes.editors.retain(|_, item| is_open(item));
        let shown = self.shown_editors();
        let now = shown
            .iter()
            .map(|(editor, ..)| editor.entity_id())
            .collect();
        for id in std::mem::replace(&mut self.lookalikes.shown, now) {
            if !self.lookalikes.shown.contains(&id)
                && let Some(marks) = self.lookalikes.editors.get(&id)
            {
                // The bar is back when the document is.
                marks.update(cx, |marks, _| marks.is_closed = false);
            }
        }
        for (editor, path, language) in shown {
            let setup = self.lookalikes_setup(path.as_deref(), &language);
            let marks = self.lookalikes_of(&editor, setup, cx);
            marks.update(cx, Marks::sync);
        }
    }

    pub(super) fn lookalikes_setup(&self, path: Option<&Path>, language: &str) -> Setup {
        let is_trusted = self.trust.trusted;
        let setup = self
            .settings
            .lookalikes(path, language, is_trusted, &self.lookalikes.locale);
        Setup {
            syntax: self.comments_of(language).cloned(),
            ..setup
        }
    }

    /// The marks of an editor. Its window brings them up to date.
    pub(super) fn lookalikes_of(
        &mut self,
        editor: &Entity<EditorState>,
        setup: Setup,
        cx: &mut App,
    ) -> Entity<Marks> {
        let id = editor.entity_id();
        let marks = self.lookalikes.editors.entry(id);
        let marks = marks.or_insert_with(|| cx.new(|cx| Marks::new(editor, cx)));
        if marks.read(cx).setup.as_ref() != Some(&setup) {
            marks.update(cx, |marks, cx| {
                marks.setup = Some(setup);
                marks.read(cx);
            });
        }
        marks.clone()
    }

    /// What a hover says about unusual characters at a place.
    pub(super) fn letter_notes(
        &self,
        editor: EntityId,
        anchor: &Range<usize>,
        cx: &App,
    ) -> Vec<Note> {
        let Some(marks) = self.lookalikes.of(editor) else {
            return vec![];
        };
        let marks = marks.read(cx).at(anchor, cx).into_iter();
        marks
            .map(|mark| Note {
                text: mark.explanation(),
                link: mark.link(),
                range: mark.range,
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup(user: Value, language: &str, is_trusted: bool) -> Setup {
        let settings = settings::Settings {
            user,
            ..Default::default()
        };
        settings.lookalikes(None, language, is_trusted, "ru-RU")
    }

    #[test]
    fn settings_choose_the_characters() {
        let usual = setup(json!({}), "rust", true);
        let rules = &usual.rules;
        assert!(rules.ambiguous && rules.invisible && !rules.not_ascii);
        assert!(usual.strings && !usual.comments);
        assert_eq!(rules.languages, ["ru", "_vscode"]);
        let strange = setup(json!({}), "rust", false);
        assert!(strange.rules.not_ascii && strange.comments && strange.strings);
        let user = json!({
            NOT_ASCII: true, INVISIBLE: false, STRINGS: "inUntrustedWorkspace", COMMENTS: true,
            LETTERS: {"é": true, "а": false}, LANGUAGES: {"_os": false, "ja": true},
            "[rust]": {AMBIGUOUS: false, LETTERS: {"ü": true}},
        });
        let own = setup(user, "rust", true);
        assert!(own.rules.not_ascii && !own.rules.ambiguous && !own.rules.invisible);
        assert!(own.comments && !own.strings);
        assert_eq!(own.rules.allowed, ['é', 'ü'].into());
        assert_eq!(own.rules.languages, ["_vscode", "ja"]);
    }

    #[test]
    fn comments_and_strings_have_boxes_if_the_settings_want_them() {
        let text = Rope::from("let а = \"а\"; // а");
        let seen = |user| {
            let setup = setup(user, "rust", true);
            setup.read(&text).places
        };
        let none = json!({"_os": false});
        use Inside::*;
        assert_eq!(seen(json!({LANGUAGES: none})), [Code, String]);
        assert_eq!(
            seen(json!({LANGUAGES: none, STRINGS: false, COMMENTS: true})),
            [Code, Comment]
        );
        assert!(seen(json!({})).is_empty());
        assert_eq!(
            setup(json!({}), "rust", true).read(&Rope::from("fn main() {}\n")),
            Seen::default()
        );
    }

    #[test]
    fn a_crowd_has_a_bar_instead_of_boxes() {
        let text = Rope::from("aаa а\u{200b}\n".repeat(600).as_str());
        let mut wanted = setup(json!({LANGUAGES: {"_os": false}}), "plaintext", true);
        let seen = wanted.read(&text);
        assert!(seen.ranges.is_empty() && seen.places.is_empty());
        assert_eq!(seen.crowd, Some(Crowd::Ambiguous));
        wanted.rules.not_ascii = true;
        assert_eq!(wanted.read(&text).crowd, Some(Crowd::NotAscii));
        wanted.rules.not_ascii = false;
        wanted.rules.ambiguous = false;
        assert_eq!(wanted.read(&text).crowd, None);
        let text = Rope::from("a\u{200b}".repeat(1001).as_str());
        assert_eq!(wanted.read(&text).crowd, Some(Crowd::Invisible));
    }

    #[test]
    fn a_hover_says_what_is_odd() {
        let mark = |letter, reason| Mark {
            letter,
            reason,
            place: Inside::String,
            range: 0..1,
        };
        let odd = mark('а', Reason::Ambiguous('a'));
        assert_eq!(
            odd.explanation(),
            "The character `U+0430` \"`а`\" could be confused with the ASCII character `U+0061` \"`a`\", which is more common in source code."
        );
        assert_eq!(
            odd.link(),
            "[Adjust settings](command:editor.action.unicodeHighlight.showExcludeOptions?%7B%22codePoint%22%3A1072%2C%22inComment%22%3Afalse%2C%22inString%22%3Atrue%7D \"Configure Unicode Highlight Options\")"
        );
        assert_eq!(
            mark('\u{200b}', Reason::Invisible).explanation(),
            "The character `U+200b` is invisible."
        );
        assert_eq!(
            mark('é', Reason::NotAscii).explanation(),
            "The character `U+00e9` \"`é`\" is not a basic ASCII character."
        );
        assert_eq!(named('`', "`"), "`U+0060` \"`` ` ``\"");
        assert_eq!(named('é', ""), "U+00e9 \"é\"");
    }
}
