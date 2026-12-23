//! Colored brackets, the pair at the cursor and lines between the brackets
//! of a pair.
mod colors;
pub(super) mod find;
mod text_kinds;
use super::*;
use colors::Colors;
use find::{Bracket, Found, Language, Languages, Pair};
use gpui::{App, EntityId, HighlightStyle, Subscription, WeakEntity, rgba};
use gpui_kit::component::input::{
    InputEditsEvent, OverviewRulerDecoration, OverviewRulerDecorationCollection, RangeDecoration,
    RangeDecorationCollection, RangeDecorationStyle, Rope, TextDecoration,
    TextDecorationCollection,
};
use std::{cell::Cell, collections::HashMap, ops::Range, sync::Arc};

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

struct Edit {
    from: usize,
    removed: usize,
    inserted: usize,
}

struct Layers {
    colors: TextDecorationCollection,
    fills: RangeDecorationCollection,
    texts: TextDecorationCollection,
    ruler: OverviewRulerDecorationCollection,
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
    is_suspect: bool,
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
            ruler: state.create_overview_ruler_decorations_collection(vec![], cx),
        });
        let edits = cx.subscribe(editor, |this, _, event: &InputEditsEvent, _| {
            this.edited(event);
        });
        let changes = cx.observe(editor, |this, _, _| this.is_suspect = true);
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
            is_suspect: false,
            is_unpainted: false,
            marks: vec![],
            _editor: [edits, changes],
        }
    }

    fn edited(&mut self, event: &InputEditsEvent) {
        for (edit, text) in event.edits() {
            let edit = Edit {
                from: edit.start_byte,
                removed: edit.old_end_byte - edit.start_byte,
                inserted: edit.new_end_byte - edit.start_byte,
            };
            // The editor moves its colors in the same way. It could keep one
            // for a bracket that is gone.
            self.is_unpainted |= self.found.edited(edit.from, edit.removed, edit.inserted);
            self.edits.push(edit);
            self.text = text.clone();
            self.is_old = true;
        }
    }

    /// Bring everything up to date before the editor draws.
    pub fn sync(&mut self, has_focus: bool, cx: &mut Context<Self>) {
        let Some(editor) = self.editor.upgrade() else {
            return;
        };
        if std::mem::take(&mut self.is_suspect) && *editor.read(cx).text() != self.text {
            self.text = editor.read(cx).text().clone();
            self.found = Found::default();
            self.reading = None;
            self.is_old = true;
            self.is_unpainted = true;
        }
        if self.is_old && self.setup.needs_pairs() {
            self.read(cx);
        }
        let colors = Colors::read(cx);
        if self.colors != colors {
            self.colors = colors;
            self.is_unpainted = true;
            self.marks.clear();
        }
        if std::mem::take(&mut self.is_unpainted) {
            self.paint(cx);
        }
        let marks = match has_focus {
            true => self.pairs_at_cursors(editor.read(cx)),
            false => vec![],
        };
        if self.marks != marks {
            self.marks = marks;
            self.mark(cx);
        }
    }

    fn read(&mut self, cx: &mut Context<Self>) {
        if self.reading.is_some() {
            return;
        }
        self.is_old = false;
        self.edits.clear();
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

    /// Whether a closing bracket behind a place needs an opening one. This is
    /// asked for the text before a key and answered for the one after it.
    pub fn lacks_opening(&self, old: &str, new: &str, at: usize, closing: &str) -> bool {
        // After quick typing, the brackets of the old text are not there yet.
        if self.reading.is_none() && self.edits.len() <= 2 {
            return self.found.lacks_opening(at, new, closing);
        }
        let added = new.len() - old.len();
        old.len() <= MOST_BYTES_AT_ONCE
            && find::find(old, &self.languages)
                .is_some_and(|found| found.lacks_opening(at - added, old, closing))
    }

    fn color_of(&self, level: usize, own_level: usize) -> Option<u32> {
        let level = match self.setup.separate {
            true => own_level,
            false => level,
        };
        let colors = &self.colors.levels;
        colors.get(level % colors.len().max(1)).copied()
    }

    fn paint(&self, cx: &mut App) {
        let brackets: &[Bracket] = match self.setup.colored {
            true => &self.found.brackets,
            false => &[],
        };
        let decorations = brackets.iter().filter_map(|item| {
            let color = match item.alone {
                true => self.colors.alone,
                false => self.color_of(item.level, item.own_level)?,
            };
            Some(TextDecoration::new(item.range.clone(), ink(color)))
        });
        self.layers.colors.set(decorations.collect(), cx);
    }

    /// Both brackets of each cursor's pair, and whether the cursor touches
    /// one of them.
    fn pairs_at_cursors(&self, editor: &EditorState) -> Vec<(Range<usize>, bool)> {
        let matching = self.setup.matching;
        let cursors = editor.selections();
        if matching == Matching::Never || cursors.len() > MOST_CURSORS {
            return vec![];
        }
        let mut marks = vec![];
        for (range, _) in cursors.iter().filter(|(range, _)| range.is_empty()) {
            let near = self.found.touching(range.start);
            let around = || match matching {
                Matching::Always => self.found.enclosing(range.start),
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
        Languages {
            main: setup.language.clone(),
            known,
            tab_size: setup.tab_size,
        }
    }

    pub(super) fn sync_brackets(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let is_open = |item: &Entity<Brackets>| item.read(cx).editor.upgrade().is_some();
        self.brackets.editors.retain(|_, item| is_open(item));
        let mut shown = vec![];
        for group in 0..self.groups.len() {
            let tab = self.groups.selected(group);
            let Some(tab) = tab.and_then(|index| self.tabs.get(index)) else {
                continue;
            };
            let tab_size =
                |path, language| self.settings.indentation(path, language).style.tab_size;
            let mut add = |editor: &Entity<EditorState>, path, language: &str, tab_size| {
                let setup = self.bracket_setup(path, language, tab_size);
                shown.push((editor.clone(), setup));
            };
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
                Tab::Notebook(book) => {
                    for (editor, language) in book.code() {
                        add(editor, None, language, tab_size(None, language));
                    }
                }
                _ => {
                    if let Some(doc) = tab.doc() {
                        let size = doc.indent.editor().tab_size;
                        add(&doc.editor, doc.path.as_deref(), doc.language(), size);
                    }
                }
            }
        }
        for (editor, setup) in shown {
            let has_focus = editor.focus_handle(cx).is_focused(window);
            let item = self.configure_brackets(&editor, setup, cx);
            item.update(cx, |item, cx| item.sync(has_focus, cx));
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
