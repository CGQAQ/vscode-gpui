//! Colored brackets, the pair at the cursor and lines between the brackets
//! of a pair.
mod colors;
pub(super) mod find;
mod grammars;
pub(super) mod still;
pub(super) mod text_kinds;
use super::*;
pub(super) use colors::Colors;
use find::{Bracket, Found, Language, Languages, Pair};
use gpui::{App, EntityId, HighlightStyle, Subscription, WeakEntity, rgba};
use gpui_kit::component::input::{
    InputEditsEvent, OverviewRulerDecoration, RangeDecoration, RangeDecorationCollection,
    RangeDecorationStyle, Rope, TextDecoration, TextDecorationCollection,
};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    ops::Range,
    rc::Rc,
    sync::Arc,
};
use text_watch::Doubt;

/// The brackets of a longer text are only read in the background.
const MOST_BYTES_AT_ONCE: usize = 100_000;
/// With more cursors, none of them shows its pair.
const MOST_CURSORS: usize = 100;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Matching {
    /// The pair around the cursor shows too.
    #[default]
    Always,
    /// Only a pair that the cursor touches.
    Near,
    Never,
}

/// What the settings ask for in one editor.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Setup {
    language: String,
    tab_size: usize,
    revision: u64,
    path: Option<PathBuf>,
    colored: bool,
    separate: bool,
    matching: Matching,
    guides: bool,
}

impl Setup {
    fn needs_pairs(&self) -> bool {
        self.colored || self.guides || self.matching != Matching::Never
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
struct Edit {
    from: usize,
    removed: usize,
    inserted: usize,
}

impl Edit {
    /// The part that is different. Some commands replace the whole text to
    /// change a few places in it.
    fn shrunk(self, old: &Rope, new: &Rope) -> Self {
        // An input method changes the text without a report. Its last edit
        // starts from the text before that.
        let is_known = old.len() + self.inserted == new.len() + self.removed
            && old.is_char_boundary(self.from)
            && old.is_char_boundary(self.from + self.removed);
        let whole = Self {
            from: 0,
            removed: old.len(),
            inserted: new.len(),
        };
        let edit = if is_known { self } else { whole };
        if edit.removed == 0 || edit.inserted == 0 {
            return edit;
        }
        let old = old.slice(edit.from..edit.from + edit.removed).to_string();
        let new = new.slice(edit.from..edit.from + edit.inserted).to_string();
        let same = |(a, b): &(char, char)| a == b;
        let length = |(c, _): (char, char)| c.len_utf8();
        let pairs = old.chars().zip(new.chars());
        let start = pairs.take_while(same).map(length).sum::<usize>();
        let (old, new) = (&old[start..], &new[start..]);
        let pairs = old.chars().rev().zip(new.chars().rev());
        let end = pairs.take_while(same).map(length).sum::<usize>();
        Self {
            from: edit.from + start,
            removed: old.len() - end,
            inserted: new.len() - end,
        }
    }
}

struct Layers {
    colors: TextDecorationCollection,
    fills: RangeDecorationCollection,
    texts: TextDecorationCollection,
    ruler: ruler::Ruler,
}

/// Brackets of one editor. They follow edits until they are read again.
pub struct Brackets {
    editor: WeakEntity<EditorState>,
    text: Rope,
    setup: Setup,
    languages: Arc<Languages>,
    colors: Colors,
    pub found: Found,
    layers: Layers,
    reading: Option<Task<()>>,
    /// Edits since the text that is being read.
    edits: Vec<Edit>,
    /// The found brackets belong to another text.
    is_old: bool,
    /// The editor could have another text without an edit.
    doubt: Doubt,
    /// The editor shows other brackets than the found ones.
    is_unpainted: bool,
    marks: Vec<(Range<usize>, bool)>,
    _editor: [Subscription; 2],
}

impl Brackets {
    fn new(editor: &Entity<EditorState>, cx: &mut Context<Self>) -> Self {
        let layers = editor.update(cx, |state, cx| Layers {
            colors: state.create_decorations_collection(vec![], cx),
            fills: state.create_range_decorations_collection(vec![], cx),
            texts: state.create_decorations_collection(vec![], cx),
            ruler: ruler::Ruler::new(state, vec![], cx),
        });
        let edits = cx.subscribe(editor, |this, _, event: &InputEditsEvent, _| {
            this.edited(event);
        });
        let changes = cx.observe(editor, |this, editor, cx| this.doubt.note(editor.read(cx)));
        Self {
            editor: editor.downgrade(),
            text: editor.read(cx).text().clone(),
            setup: Setup::default(),
            languages: Default::default(),
            colors: Colors::default(),
            found: Found::default(),
            layers,
            reading: None,
            edits: vec![],
            is_old: true,
            doubt: Doubt::None,
            is_unpainted: false,
            marks: vec![],
            _editor: [edits, changes],
        }
    }

    fn edited(&mut self, event: &InputEditsEvent) {
        for (edit, text) in event.edits() {
            let whole = Edit {
                from: edit.start_byte,
                removed: edit.old_end_byte - edit.start_byte,
                inserted: edit.new_end_byte - edit.start_byte,
            };
            let edit = whole.shrunk(&self.text, text);
            if edit != whole {
                // The editor has lost the colors in text that stays the same.
                self.is_unpainted = true;
            }
            // The editor moves its colors in the same way. It could keep one
            // for a bracket that is gone.
            self.is_unpainted |= self.found.edited(edit.from, edit.removed, edit.inserted);
            self.edits.push(edit);
            self.text = text.clone();
            self.is_old = true;
        }
    }

    /// Bring everything up to date before the editor draws.
    pub fn sync(&mut self, has_focus: bool, owner: WeakEntity<Workbench>, cx: &mut Context<Self>) {
        let Some(editor) = self.editor.upgrade() else {
            return;
        };
        let text = editor.read(cx).text();
        let doubt = std::mem::take(&mut self.doubt);
        if self.text.len().min(text.len()) > find::MOST_BYTES {
            // Neither of them has pairs.
            self.text = text.clone();
        } else if doubt.is_right(text, &self.text) {
            self.text = text.clone();
            self.found = Found::default();
            self.reading = None;
            self.is_old = true;
            self.is_unpainted = true;
        }
        if self.is_old && self.setup.needs_pairs() {
            self.read(owner, cx);
        }
        let colors = Colors::read(cx);
        if self.colors != colors {
            self.colors = colors;
            self.is_unpainted = true;
            self.marks.clear();
        }
        let is_unpainted = std::mem::take(&mut self.is_unpainted);
        if is_unpainted {
            self.paint(cx);
        }
        let marks = match has_focus {
            true => self.pairs_at_cursors(editor.read(cx)),
            false => vec![],
        };
        if self.marks != marks || is_unpainted {
            self.marks = marks;
            self.mark(cx);
        }
    }

    fn read(&mut self, owner: WeakEntity<Workbench>, cx: &mut Context<Self>) {
        if self.reading.is_some() {
            return;
        }
        self.is_old = false;
        self.edits.clear();
        if self.text.len() > find::MOST_BYTES {
            self.is_unpainted |= !self.found.brackets.is_empty();
            self.found = Found::default();
            return;
        }
        if self.languages.grammars.is_some() {
            self.reading = Some(self.read_with(owner, cx));
            return;
        }
        let (text, languages) = (self.text.clone(), self.languages.clone());
        let work = cx.background_spawn(async move { find::find(&text.to_string(), &languages) });
        self.reading = Some(cx.spawn(async move |this, cx| {
            // A text that takes too long has no pairs.
            let found = work.await.unwrap_or_default();
            let _ = this.update(cx, |this, cx| this.show(found, cx));
        }));
    }

    fn show(&mut self, mut found: Found, cx: &mut Context<Self>) {
        self.reading = None;
        for edit in self.edits.drain(..) {
            found.edited(edit.from, edit.removed, edit.inserted);
        }
        self.is_unpainted |= found.brackets != self.found.brackets;
        self.found = found;
        cx.notify();
    }

    /// What the editor shows, or none if it is about to show other brackets.
    #[cfg(feature = "smoke")]
    pub fn drawn(&self, cx: &App) -> Option<Vec<Range<usize>>> {
        (!self.is_unpainted).then(|| self.layers.colors.get_ranges(cx))
    }

    #[cfg(feature = "smoke")]
    pub fn marks(&self) -> &[(Range<usize>, bool)] {
        &self.marks
    }

    /// Whether a closing bracket behind a place needs an opening one.
    pub fn lacks_opening(&self, text: &str, at: usize, closing: &str) -> bool {
        // After quick typing, the brackets of the text are not there yet.
        if self.setup.needs_pairs()
            && !self.is_old
            && self.reading.is_none()
            && self.text.len() == text.len()
        {
            return self.found.lacks_opening(at, text, closing);
        }
        text.len() <= MOST_BYTES_AT_ONCE
            && find::find(text, &self.languages)
                .is_some_and(|found| found.lacks_opening(at, text, closing))
    }

    /// The text in the brackets or quotes beside a place.
    pub fn inside(&self, at: usize) -> Option<Range<usize>> {
        let is_ready = self.setup.needs_pairs() && !self.is_old && self.reading.is_none();
        let small = self.text.len() <= MOST_BYTES_AT_ONCE;
        let text = (small || is_ready).then(|| self.text.to_string())?;
        let found = if is_ready {
            self.found.inside(at)
        } else {
            find::find(&text, &self.languages).and_then(|found| found.inside(at))
        };
        found.or_else(|| find::quoted(&text, &self.languages, at))
    }

    /// What selections at some places grow to, from the inside out.
    pub fn growing(&self, text: &Rope, places: &[usize]) -> Vec<Vec<Range<usize>>> {
        let is_known = self.setup.needs_pairs() && !self.is_old && self.reading.is_none();
        let is_ready = is_known && document::same_text(text, &self.text);
        if !is_ready && text.len() > MOST_BYTES_AT_ONCE {
            return vec![];
        }
        let text = text.to_string();
        let grow = |found: &find::Found| {
            let all = places.iter().map(|&at| found.growing(&text, at));
            all.collect()
        };
        match is_ready {
            true => grow(&self.found),
            false => find::find(&text, &self.languages).map_or(vec![], |found| grow(&found)),
        }
    }

    fn paint(&self, cx: &mut App) {
        let brackets: &[Bracket] = match self.setup.colored {
            true => &self.found.brackets,
            false => &[],
        };
        let decorations = brackets.iter().filter_map(|item| {
            let color = self.colors.of(item, self.setup.separate)?;
            Some(TextDecoration::new(item.range.clone(), ink(color)))
        });
        self.layers.colors.set(decorations.collect(), cx);
    }

    /// Both brackets of each cursor's pair, and whether the cursor touches
    /// one of them.
    fn pairs_at_cursors(&self, editor: &EditorState) -> Vec<(Range<usize>, bool)> {
        pairs_at(&self.found, self.setup.matching, &editor.selections())
    }

    fn mark(&self, cx: &mut App) {
        let colors = &self.colors;
        let ranges = || self.marks.iter().map(|(range, _)| range.clone());
        let style = |style, color: u32| {
            ranges().map(move |range| {
                let mark = RangeDecoration::new(range).with_style(style);
                mark.with_color(rgba(color).into())
            })
        };
        let fills = style(RangeDecorationStyle::Fill, colors.fill);
        let frames = style(RangeDecorationStyle::Frame, colors.border);
        self.layers.fills.set(fills.chain(frames).collect(), cx);
        let texts = colors
            .matched
            .map(|color| ranges().map(move |range| TextDecoration::new(range, ink(color))));
        self.layers
            .texts
            .set(texts.into_iter().flatten().collect(), cx);
        let ruler = self.marks.iter().filter(|(_, near)| *near);
        let ruler = ruler.map(|(range, _)| {
            let mark = OverviewRulerDecoration::new(range.clone());
            mark.with_color(rgba(colors.ruler).into())
        });
        self.layers.ruler.set(ruler.collect(), cx);
    }

    /// Lines in the color of a pair, or none for a color that is not there.
    pub fn guide_color(&self, pair: &Pair, is_active: bool) -> Option<u32> {
        let colors = &self.colors.guides;
        let level = match self.setup.separate {
            true => pair.own_level,
            false => pair.level,
        };
        let [idle, active] = colors.get(level % colors.len().max(1))?;
        Some(if is_active { *active } else { *idle })
    }
}

fn pairs_at(
    found: &Found,
    matching: Matching,
    cursors: &[(Range<usize>, bool)],
) -> Vec<(Range<usize>, bool)> {
    if matching == Matching::Never || cursors.len() > MOST_CURSORS {
        return vec![];
    }
    let mut marks = vec![];
    for (range, _) in cursors.iter().filter(|(range, _)| range.is_empty()) {
        let near = found.touching(range.start);
        let around = || match matching {
            Matching::Always => found.enclosing(range.start),
            _ => None,
        };
        if let Some(pair) = near.or_else(around) {
            marks.push((pair.open.clone(), near.is_some()));
            marks.extend(pair.close.clone().map(|close| (close, near.is_some())));
        }
    }
    marks.sort_unstable_by_key(|(range, near)| (range.start, !near));
    marks.dedup_by(|next, last| next.0 == last.0);
    marks
}

fn ink(color: u32) -> HighlightStyle {
    HighlightStyle {
        color: Some(rgba(color).into()),
        ..Default::default()
    }
}

/// The brackets of every open editor.
#[derive(Default)]
pub struct Store {
    editors: HashMap<EntityId, Entity<Brackets>>,
    /// Grows when a language or a setting changes.
    revision: Cell<u64>,
}

impl Store {
    pub fn forget_rules(&self) {
        self.revision.set(self.revision.get() + 1);
    }

    pub fn of(&self, editor: EntityId) -> Option<&Entity<Brackets>> {
        self.editors.get(&editor)
    }
}

impl Workbench {
    pub(super) fn bracket_setup(
        &self,
        path: Option<&Path>,
        language: &str,
        tab_size: usize,
    ) -> Setup {
        let at = |key| self.settings.at(path, key, language);
        Setup {
            language: language.to_owned(),
            tab_size,
            revision: self.brackets.revision.get(),
            path: path.map(Path::to_owned),
            colored: at("editor.bracketPairColorization.enabled") != false,
            separate: at("editor.bracketPairColorization.independentColorPoolPerBracketType")
                == true,
            matching: match at("editor.matchBrackets").as_str() {
                Some("never") => Matching::Never,
                Some("near") => Matching::Near,
                _ => Matching::Always,
            },
            guides: self
                .settings
                .bracket_guides(path, language, tab_size)
                .is_some(),
        }
    }

    /// Pairs of a language, and of all languages that it can contain.
    fn bracket_languages(&self, setup: &Setup) -> Languages {
        let mut known = HashMap::new();
        let mut names = vec![setup.language.as_str()];
        if text_kinds::has_embedded(&setup.language) {
            names.extend(self.language_rules.names());
        }
        for name in names {
            let (pairs, colored) = self.language_rules.brackets(name);
            let chosen = |key| {
                let value = self.settings.at(setup.path.as_deref(), key, name);
                serde_json::from_value::<Vec<[String; 2]>>(value.clone())
                    .ok()
                    .filter(|pairs| line_commands::valid_brackets(pairs))
            };
            known.insert(
                name.to_owned(),
                Language {
                    pairs: chosen("editor.language.brackets").unwrap_or(pairs),
                    colored: chosen("editor.language.colorizedBracketPairs").or(colored),
                    comments: self.comments_of(name).cloned(),
                },
            );
        }
        let layer = &self.layers.brackets;
        let asks = layer.enabled && text_kinds::needs_grammar(&setup.language);
        Languages {
            main: setup.language.clone(),
            grammars: asks.then_some(layer.round),
            known,
            tab_size: setup.tab_size,
        }
    }

    pub(super) fn sync_brackets(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let is_open = |item: &Entity<Brackets>| item.read(cx).editor.upgrade().is_some();
        self.brackets.editors.retain(|_, item| is_open(item));
        let mut shown = vec![];
        // Only this window knows whether its editors have the keyboard.
        let here = self.number_of(window).unwrap_or(groups::MAIN);
        for group in self.groups.groups_in(here) {
            let selected = self.groups.showing(group);
            let Some(tab) = selected.and_then(|index| self.tabs.get(index)) else {
                continue;
            };
            let tab_size =
                |path, language| self.settings.indentation(path, language).style.tab_size;
            let mut add = |editor: &Entity<EditorState>, path, language: &str, tab_size| {
                let setup = self.bracket_setup(path, language, tab_size);
                shown.push((editor.clone(), setup));
            };
            let other = selected.and_then(|index| self.other_half(index));
            if let Some((editor, path, language)) = other {
                add(editor, path, language, tab_size(path, language));
            }
            match tab {
                Tab::Linked(view) => {
                    let path = view.path.as_deref();
                    let language = view.language.as_str();
                    add(&view.editor, path, language, tab_size(path, language));
                }
                Tab::Virtual(doc) => {
                    add(
                        &doc.editor,
                        None,
                        &doc.language,
                        tab_size(None, &doc.language),
                    );
                }
                Tab::Notebook(book) | Tab::Twin(book) => {
                    for doc in book.near_texts() {
                        let size = doc.indent.tab_size;
                        add(&doc.editor, doc.place(), doc.language(), size);
                    }
                }
                _ => {
                    if let Some(doc) = tab.own_text() {
                        let size = doc.indent.editor().tab_size;
                        add(&doc.editor, doc.path.as_deref(), doc.language(), size);
                        for side in self.beside_result(doc) {
                            add(side, None, doc.language(), size);
                        }
                    }
                }
            }
        }
        for (editor, setup) in shown {
            let has_focus = editor.focus_handle(cx).is_focused(window);
            let item = self.configure_brackets(&editor, setup, cx);
            let owner = cx.weak_entity();
            item.update(cx, |item, cx| item.sync(has_focus, owner, cx));
        }
    }

    pub(super) fn configure_brackets(
        &mut self,
        editor: &Entity<EditorState>,
        setup: Setup,
        cx: &mut App,
    ) -> Entity<Brackets> {
        let id = editor.entity_id();
        let item = self.brackets.editors.get(&id).cloned();
        let item = item.unwrap_or_else(|| {
            let item = cx.new(|cx| Brackets::new(editor, cx));
            self.brackets.editors.insert(id, item.clone());
            item
        });
        let languages =
            (item.read(cx).setup != setup).then(|| Arc::new(self.bracket_languages(&setup)));
        if let Some(languages) = languages {
            item.update(cx, |item, cx| {
                item.is_unpainted |=
                    item.setup.colored != setup.colored || item.setup.separate != setup.separate;
                item.setup = setup;
                if item.languages != languages {
                    item.languages = languages;
                    item.is_old = true;
                }
                cx.notify();
            });
        }
        item
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_brackets_around_a_change_in_a_replaced_text() {
        let shrunk = |from: usize, old: &str, new: &str| {
            let whole = Edit {
                from,
                removed: old.len() - from,
                inserted: new.len() - from,
            };
            let edit = whole.shrunk(&Rope::from(old), &Rope::from(new));
            (edit.from, edit.removed, edit.inserted)
        };
        assert_eq!(shrunk(0, "(a) b (c)", "(a) long (c)"), (4, 1, 4));
        assert_eq!(shrunk(1, "(é) é", "(é) è"), (5, 2, 2));
        assert_eq!(shrunk(0, "aaa", "aa"), (2, 1, 0));
        assert_eq!(shrunk(0, "same", "same"), (4, 0, 0));
        // An input method had already added a letter when it reported this.
        let late = Edit {
            from: 0,
            removed: 5,
            inserted: 8,
        };
        let edit = late.shrunk(&Rope::from("(é)ｎ)"), &Rope::from("(é)日)"));
        assert_eq!((edit.from, edit.removed, edit.inserted), (4, 3, 3));
        let odd = Edit {
            from: 2,
            removed: 1,
            inserted: 1,
        };
        assert_eq!(odd.shrunk(&Rope::from("(é)"), &Rope::from("(è)")).from, 1);
        // Typed text has nothing to compare.
        assert_eq!(shrunk(4, "same", "same()"), (4, 0, 2));
    }
}
