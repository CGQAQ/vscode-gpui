//! Native folds belong to the editor display map. Language providers can
//! replace its syntax candidates for a specific document version.
use super::*;
use gpui::App;
use gpui_kit::component::input::{FoldRange, RopeExt};
use std::{
    collections::{BTreeSet, HashSet},
    ops::Range,
    rc::Rc,
};

mod commands;
mod lines;
pub(super) mod mouse;
mod own;
use crate::host::FoldArgs;
use commands::{Folds, contains};
pub(super) use lines::Rules;

#[derive(Default)]
pub(super) struct Folding {
    providers: bool,
    sequence: u64,
    visible: Vec<Session>,
    /// Their ranges count until there are new ones.
    earlier: Vec<Session>,
    /// Editors whose imports were folded once.
    imports: HashSet<gpui::EntityId>,
    own: own::Store,
}

/// The lines that users made foldable in all editors.
#[derive(Clone, Copy, Default)]
pub(super) struct Own<'a>(Option<&'a own::Store>);

impl Own<'_> {
    pub(super) fn of(self, editor: &Entity<EditorState>, cx: &App) -> Vec<(usize, usize)> {
        let own = self.0.map(|own| own.of(editor, editor.read(cx).text()));
        let own = own.into_iter().flatten();
        own.map(|part| (part.start, part.end)).collect()
    }
}

impl Folding {
    pub(super) fn set_own(
        &mut self,
        editor: &Entity<EditorState>,
        own: &[(usize, usize)],
        text: &gpui_kit::component::Rope,
    ) {
        let own: Vec<_> = own.iter().map(|&(start, end)| start..end).collect();
        self.own.set(editor, &own, text);
    }

    /// Two editors of a text swap their places.
    pub(super) fn exchange(&mut self, a: &Entity<EditorState>, b: &Entity<EditorState>) {
        self.own.exchange(a, b);
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Options {
    enabled: bool,
    indent: bool,
    size: usize,
    limit: usize,
}

impl settings::Settings {
    /// Whether the lines of a text can fold.
    pub(in crate::workbench) fn folds(&self, doc: &Document) -> bool {
        self.at(doc.place(), "editor.folding", doc.language()) != false && !doc.large
    }
}

impl Options {
    fn for_doc(doc: &Document, settings: &settings::Settings) -> Self {
        let get = |key| settings.at(doc.place(), key, doc.language());
        Self {
            enabled: settings.folds(doc),
            indent: get("editor.foldingStrategy") == "indentation",
            size: doc.indent.tab_size,
            limit: get("editor.foldingMaximumRegions")
                .as_u64()
                .unwrap_or(5000)
                .clamp(1, 65535) as usize,
        }
    }
}

/// Whether indentation says what can be folded, unless an extension does. A
/// grammar of the window knows more, except where nothing closes a block. The
/// first statement in it would then get the arrow of the whole block.
fn is_local(language: &str, options: Options, rules: &Rules) -> bool {
    options.indent || rules.off_side || !document::grammars::is_native(language)
}

struct Session {
    id: u64,
    editor: Entity<EditorState>,
    path: Option<PathBuf>,
    version: u64,
    language: String,
    options: Options,
    rules: Rules,
    _timer: Option<Task<()>>,
    ranges: Option<Rc<Ranges>>,
    pending: bool,
    queued: Option<(String, FoldArgs, (Pos, Pos))>,
}

impl Session {
    /// Whether it is about this text in this editor.
    fn matches(&self, doc: &Document, editor: &Entity<EditorState>) -> bool {
        self.editor == *editor
            && self.path.as_deref() == doc.key()
            && self.version == doc.version
            && self.language == doc.language()
    }

    fn is_for(
        &self,
        (doc, editor): (&Document, &Entity<EditorState>),
        options: Options,
        rules: &Rules,
    ) -> bool {
        self.options == options && self.rules == *rules && self.matches(doc, editor)
    }

    fn is_local(&self) -> bool {
        is_local(&self.language, self.options, &self.rules)
    }

    fn cancel(&self, host: Option<&Host>) {
        if self.pending
            && let Some(host) = host
        {
            host.send(json!({"type":"dismissFolding", "session":self.id}));
        }
    }

    fn enforce(&self, own: &own::Store, cx: &mut Context<Workbench>) {
        // A background syntax parse can complete after the provider. Keep the
        // provider authoritative, including when it explicitly returned [].
        let state = self.editor.read(cx);
        let source = Source {
            ranges: self.ranges.clone(),
            own: own.of(&self.editor, state.text()),
        };
        if let Some(folds) = source.missing(state) {
            self.editor.update(cx, |state, cx| apply(folds, state, cx));
        }
    }
}

/// What can be folded, as far as that is not up to the syntax alone.
#[derive(Clone, Default)]
pub(super) struct Source {
    ranges: Option<Rc<Ranges>>,
    own: Vec<own::Lines>,
}

impl Source {
    /// The folds of an editor, unless it has them already.
    fn missing(&self, state: &EditorState) -> Option<Vec<FoldRange>> {
        let now = state.fold_candidates();
        let found = self.ranges.as_ref().map_or(now, |ranges| &ranges.folds);
        if self.own.is_empty() {
            return (found != now).then(|| found.to_vec());
        }
        let all = own::merge(found, &self.own, state.text().lines_len()).0;
        (all != now).then_some(all)
    }
}

/// Keep code folded while the editor looks for the lines to fold again. It does
/// that when hints or colors change, and it opens the folds it did not find.
pub(super) fn keep(
    state: &Entity<EditorState>,
    source: Source,
    cx: &App,
) -> impl IntoElement + use<> {
    let (state, folds) = (state.clone(), tracked::Folds::capture(state.read(cx)));
    gpui::canvas(
        move |_, _, cx| {
            state.update(cx, |state, cx| {
                if let Some(folds) = source.missing(state) {
                    apply(folds, state, cx);
                }
                folds.restore(state, &document::Tracked::default(), None, cx);
            });
        },
        |_, _, _, _| (),
    )
    .absolute()
    .size_0()
}

#[derive(Default)]
pub(super) struct Ranges {
    folds: Vec<FoldRange>,
    kinds: BTreeMap<usize, String>,
}

impl Ranges {
    fn from_host(items: Vec<host::FoldingRange>, count: usize, limit: usize) -> Self {
        let mut result = Self::default();
        for item in items {
            if item.start.saturating_add(1) >= item.end
                || item.end > count
                || result
                    .folds
                    .last()
                    .is_some_and(|r| r.start_line >= item.start)
            {
                continue;
            }
            result.folds.push(FoldRange::new(item.start, item.end));
            if let Some(kind) = item.kind {
                result.kinds.insert(item.start, kind);
            }
            if result.folds.len() == limit {
                break;
            }
        }
        result
    }

    /// Imports to fold, except those with a cursor inside.
    fn imports(&self, state: &EditorState) -> Vec<usize> {
        let carets = state
            .selections()
            .iter()
            .map(|(range, reversed)| {
                let caret = if *reversed { range.start } else { range.end };
                state.text().offset_to_point(caret).row
            })
            .collect::<Vec<_>>();
        self.folds
            .iter()
            .filter(|fold| {
                self.kinds
                    .get(&fold.start_line)
                    .is_some_and(|kind| kind == "imports")
            })
            .filter(|fold| {
                let hidden = fold.start_line + 1..fold.end_line;
                !carets.iter().any(|row| hidden.contains(row))
            })
            .map(|fold| fold.start_line)
            .collect()
    }
}

fn apply(folds: Vec<FoldRange>, state: &mut EditorState, cx: &mut Context<EditorState>) {
    // GPUI keys a fold by its header. Reapply open/closed state when a
    // refreshed provider moves the end of an already collapsed region.
    let changed: Vec<_> = state
        .display_map()
        .folded_ranges()
        .iter()
        .filter(|old| {
            folds
                .binary_search_by_key(&old.start_line, |r| r.start_line)
                .is_ok_and(|i| folds[i].end_line != old.end_line)
        })
        .map(|r| r.start_line)
        .collect();
    for &line in &changed {
        state.set_folded(line, false, cx);
    }
    state.apply_highlighter_fold_candidates(folds, cx);
    for line in changed {
        state.set_folded(line, true, cx);
    }
}

pub(super) fn indent_candidates(text: &str, size: usize, rules: &Rules) -> Vec<FoldRange> {
    lines::ranges(text, size.max(1), 65535, rules).folds
}

impl Workbench {
    pub(super) fn fold_source(&self, editor: &Entity<EditorState>, cx: &App) -> Source {
        let mut sessions = self.folding.visible.iter();
        let session = sessions.find(|session| session.editor == *editor);
        let session = session.filter(|session| session.options.enabled);
        session.map_or_else(Source::default, |session| Source {
            ranges: session.ranges.clone(),
            own: self.folding.own.of(editor, editor.read(cx).text()),
        })
    }

    /// The text of an editor changed.
    pub(super) fn folds_edited(&mut self, editor: gpui::EntityId, edits: &document::Tracked) {
        self.folding.own.follow(editor, edits);
    }

    /// The lines of parts that someone chose to fold.
    pub(super) fn own_folds(&self, editor: &Entity<EditorState>, cx: &App) -> Vec<(usize, usize)> {
        self.folds_of_users().of(editor, cx)
    }

    pub(super) fn folds_of_users(&self) -> Own<'_> {
        Own(Some(&self.folding.own))
    }

    pub(super) fn recall_folds(
        &mut self,
        editor: &Entity<EditorState>,
        own: &[(usize, usize)],
        cx: &App,
    ) {
        (self.folding).set_own(editor, own, editor.read(cx).text());
    }

    pub(super) fn refresh_folding(&mut self, providers: bool, cx: &mut Context<Self>) {
        self.folding.providers = providers;
        for session in self.folding.visible.drain(..) {
            session.cancel(self.host.as_ref());
            let is_local = session.is_local();
            if !providers && !is_local && session.ranges.is_some() {
                session.editor.update(cx, |state, cx| state.refresh(cx));
            }
            if providers || is_local {
                self.folding.earlier.push(session);
            }
        }
        cx.notify();
    }

    pub(super) fn sync_folding(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let mut folding = std::mem::take(&mut self.folding);
        let shown =
            (0..self.groups.len()).filter_map(|group| self.tabs.get(self.groups.selected(group)?));
        let texts = shown.clone().filter_map(|tab| {
            let doc = tab.open_text().filter(|_| tab.editor().is_some())?;
            Some((doc, &doc.editor))
        });
        let cells = shown.filter_map(Tab::book).flat_map(|book| {
            let cells = book.folding_texts();
            cells.map(|doc| (doc, &doc.editor))
        });
        let views = self.shown_views().map(|(doc, view)| (doc, &view.editor));
        let docs = (texts.chain(cells).chain(views))
            .map(|(doc, editor)| {
                let mut options = Options::for_doc(doc, &self.settings);
                // Its lines stay next to those of the other editors.
                let key = doc.editor.entity_id().as_u64();
                options.enabled &= !self.git_merges.contains_key(&key);
                let language = doc.language();
                let own = self.comment_syntax.get(language);
                let comments = own.or_else(|| line_commands::comment_syntax(language));
                let comment = comments.and_then(|syntax| syntax.block.as_ref());
                let rules = Rules {
                    comment: comment.map(|[start, _]| start.clone()),
                    ..self.language_rules.folding(language)
                };
                (doc, editor.clone(), options, rules)
            })
            .collect::<Vec<_>>();
        folding.visible.retain(|s| {
            if docs
                .iter()
                .any(|(doc, editor, options, rules)| s.is_for((doc, editor), *options, rules))
            {
                return true;
            }
            s.cancel(self.host.as_ref());
            if docs.iter().any(|(doc, editor, ..)| s.matches(doc, editor)) {
                s.editor.update(cx, |state, cx| state.refresh(cx));
            }
            false
        });

        let earlier = std::mem::take(&mut folding.earlier);
        for (doc, editor, options, rules) in docs {
            let mut visible = folding.visible.iter();
            if let Some(session) = visible.find(|s| s.matches(doc, &editor)) {
                session.enforce(&folding.own, cx);
                continue;
            }
            folding.sequence += 1;
            let id = folding.sequence;
            editor.update(cx, |s, cx| s.set_folding(options.enabled, w, cx));
            let provider = options.enabled
                && !options.indent
                && folding.providers
                && self.host.is_some()
                && doc.key().is_some();
            let local = options.enabled && is_local(doc.language(), options, &rules);
            let timer = (local || provider).then(|| {
                let (text, rules) = (doc.text.clone(), rules.clone());
                cx.spawn(async move |owner, cx| {
                    cx.background_executor().timer(Duration::from_millis(120)).await;
                    let fallback = if local {
                        let ranges = async move { lines::ranges(&text, options.size, options.limit, &rules) };
                        Some(cx.background_spawn(ranges).await)
                    } else {
                        None
                    };
                    let _ = owner.update(cx, |app, cx| {
                        let Some(s) = app.folding.visible.iter_mut().find(|s| s.id == id) else {
                            return;
                        };
                        if let Some(ranges) = fallback {
                            s.ranges = Some(Rc::new(ranges));
                            s.enforce(&app.folding.own, cx);
                        }
                        if provider && let Some(host) = &app.host {
                            host.send(json!({"type":"foldingRanges","session":id,"path":s.path,"version":s.version}));
                        }
                    });
                })
            });
            let mut earlier = earlier.iter();
            let earlier = earlier.find(|s| s.is_for((doc, &editor), options, &rules));
            let ranges = earlier.and_then(|session| session.ranges.clone());
            folding.visible.push(Session {
                id,
                editor,
                version: doc.version,
                language: doc.language().to_owned(),
                path: doc.key().map(Path::to_owned),
                options,
                rules,
                _timer: timer,
                ranges,
                pending: provider,
                queued: None,
            });
        }
        self.folding = folding;
    }

    pub(super) fn receive_folding(
        &mut self,
        id: u64,
        path: &Path,
        version: u64,
        items: Option<Vec<host::FoldingRange>>,
        cx: &mut Context<Self>,
    ) {
        let mut visible = self.folding.visible.iter();
        let Some(session) = visible.find(|s| s.id == id && s.version == version) else {
            return;
        };
        let editor = session.editor.clone();
        let source = self.source_behind(editor.entity_id());
        let source = source.unwrap_or(editor.entity_id());
        let mut cells = (self.tabs.iter())
            .filter_map(Tab::book)
            .flat_map(|book| book.texts());
        let cell = cells.find(|doc| doc.editor == editor);
        let mut texts = self.tabs.iter().filter_map(Tab::open_text);
        let doc = cell.or_else(|| texts.find(|doc| doc.editor.entity_id() == source));
        let Some(doc) = doc.filter(|doc| doc.key() == Some(path)) else {
            return;
        };
        let active = self.tabs.get(self.active).and_then(Tab::open_text);
        let is_active = active.is_some_and(|active| active.editor == editor);
        let mut visible = self.folding.visible.iter_mut();
        let session = visible.find(|s| s.id == id && s.matches(doc, &editor));
        let Some(session) = session else {
            return;
        };
        session.pending = false;
        if let Some(items) = items {
            let count = editor.read(cx).text().lines_len();
            let ranges = Ranges::from_host(items, count, session.options.limit);
            session.ranges = Some(Rc::new(ranges));
            session.enforce(&self.folding.own, cx);
            let wanted = self.settings.at(
                doc.place(),
                "editor.foldingImportsByDefault",
                doc.language(),
            );
            if wanted == true && !self.folding.imports.contains(&editor.entity_id()) {
                let ranges = session.ranges.as_ref().unwrap();
                let imports = ranges.imports(editor.read(cx));
                if !imports.is_empty() {
                    self.folding.imports.insert(editor.entity_id());
                    editor.update(cx, |state, cx| {
                        for line in imports {
                            state.set_folded(line, true, cx);
                        }
                    });
                }
            }
        } else if !session.is_local() && session.ranges.take().is_some() {
            // The provider is gone. The syntax decides again.
            editor.update(cx, |state, cx| state.refresh(cx));
        }
        if let Some((command, args, selection)) = session.queued.take()
            && is_active
            && selection == doc.current_selection(cx)
        {
            session.run(&command, &args, doc, &self.folding.own, cx);
        }
    }
}

pub(super) fn is_command(id: &str) -> bool {
    id.starts_with("editor.fold")
        || id.starts_with("editor.unfold")
        || matches!(
            id,
            "editor.toggleFold" | "editor.toggleFoldRecursively" | "editor.toggleImportFold"
        )
        || own::handles(id)
}

/// What a key says to `editor.fold` and `editor.unfold`.
pub(super) fn arguments(id: &str, value: &serde_json::Value) -> Option<FoldArgs> {
    let takes = matches!(id, "editor.fold" | "editor.unfold") && value.is_object();
    takes.then(|| serde_json::from_value(value.clone()).ok())?
}

fn apply_command(
    id: &str,
    args: &FoldArgs,
    state: &mut EditorState,
    kinds: &BTreeMap<usize, String>,
    cx: &mut Context<EditorState>,
) {
    let closed = state.display_map().folded_ranges();
    let closed = closed.iter().map(|fold| fold.start_line).collect();
    let row = |(range, _): &(Range<usize>, bool)| state.text().offset_to_point(range.start).row;
    let lines = args.selection_lines.clone();
    let lines = lines.unwrap_or_else(|| state.selections().iter().map(row).collect());
    let folds = Folds::new(state.fold_candidates(), closed);
    for (line, closes) in folds.changes(id, args, &lines, kinds) {
        state.set_folded(line, closes, cx);
    }
    leave_closed(state, cx);
}

/// Move the cursors out of the parts that are closed.
fn leave_closed(state: &mut EditorState, cx: &mut Context<EditorState>) {
    // The display map hides buffer lines, but keyboard input still targets
    // buffer offsets. Never leave a caret typing into an invisible line.
    let mut selections = state.selections();
    let mut moved = false;
    let visible = |offset| {
        let line = state.text().offset_to_point(offset).row;
        state
            .display_map()
            .folded_ranges()
            .iter()
            .find(|r| r.start_line < line && line < r.end_line)
            .map_or(offset, |r| state.text().line_end_offset(r.start_line))
    };
    for (range, _) in &mut selections {
        let next = visible(range.start)..visible(range.end);
        moved |= next != *range;
        *range = next;
    }
    if moved {
        state.set_selections(selections, cx);
    }
}

impl Session {
    /// Fold or unfold. Before the cursor moves, this only looks for the folds.
    fn run(
        &mut self,
        id: &str,
        args: &FoldArgs,
        doc: &Document,
        own: &own::Store,
        cx: &mut Context<Workbench>,
    ) {
        let empty = self.editor.read(cx).fold_candidates().is_empty();
        // A shortcut can arrive before a language provider's first result.
        // Replay only in the same document, at the same selection.
        if self.pending && empty && self.ranges.is_none() {
            self.queued = Some((id.to_owned(), args.clone(), doc.current_selection(cx)));
            return;
        }
        if self.ranges.is_none() && (self.is_local() || empty) {
            let Options { size, limit, .. } = self.options;
            let fallback = lines::ranges(&doc.text, size, limit, &self.rules);
            self.editor
                .update(cx, |state, cx| apply(fallback.folds, state, cx));
            self.enforce(own, cx);
        }
        if own::goes(id) {
            return;
        }
        let kinds = self.kinds(id, &doc.text, own, cx);
        self.editor
            .update(cx, |state, cx| apply_command(id, args, state, &kinds, cx));
    }

    /// What the folds of a kind are, from the provider or else from the text.
    fn kinds(&self, id: &str, text: &str, own: &own::Store, cx: &App) -> BTreeMap<usize, String> {
        let state = self.editor.read(cx);
        let ranges = self.ranges.as_ref().filter(|_| !self.is_local());
        if let Some(ranges) = ranges.filter(|ranges| !ranges.kinds.is_empty()) {
            let mut kinds = ranges.kinds.clone();
            for part in own.of(&self.editor, state.text()) {
                kinds.remove(&part.start);
            }
            return kinds;
        }
        let kind = match id {
            "editor.foldAllBlockComments" => "comment",
            "editor.foldAllMarkerRegions" | "editor.unfoldAllMarkerRegions" => "region",
            _ => return BTreeMap::new(),
        };
        lines::starts(text, state.fold_candidates(), &self.rules, kind)
    }
}

impl Workbench {
    pub(super) fn fold_command(
        &mut self,
        id: &str,
        args: &FoldArgs,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.sync_folding(w, cx);
        let Some(doc) = self.tabs.get(self.active).and_then(Tab::open_text) else {
            return;
        };
        let Some(session) = self
            .folding
            .visible
            .iter_mut()
            .find(|s| s.matches(doc, &doc.editor) && s.options.enabled)
        else {
            return;
        };
        let editor = doc.editor.clone();
        match id {
            own::CREATE | own::REMOVE => self.change_own_folds(id == own::CREATE, &editor, cx),
            _ => session.run(id, args, doc, &self.folding.own, cx),
        }
        if own::goes(id) {
            let state = editor.read(cx);
            let line = state
                .text()
                .offset_to_point(state.selected_range().start)
                .row;
            if let Some(line) = own::target(id, state.fold_candidates(), line) {
                let at = Pos { line, character: 0 };
                self.set_selection(self.active, at, at, cx);
            }
        }
        self.focus_editor(w, cx);
        cx.notify();
    }

    /// Fold what is selected, or take back what someone folded that way.
    fn change_own_folds(
        &mut self,
        adds: bool,
        editor: &Entity<EditorState>,
        cx: &mut Context<Self>,
    ) {
        let state = editor.read(cx);
        let text = state.text().clone();
        let old = self.folding.own.of(editor, &text);
        let selections: Vec<_> = state
            .selections()
            .into_iter()
            .map(|(range, _)| range)
            .collect();
        if adds {
            let mut new = own::chosen(&selections, &text);
            let Some(last) = new.last().map(|part| part.start) else {
                return;
            };
            new.sort_unstable_by_key(|part| part.start);
            let old: Vec<_> = old
                .iter()
                .map(|part| FoldRange::new(part.start, part.end))
                .collect();
            let all = own::merge(&old, &new, text.lines_len()).0;
            let all: Vec<_> = all
                .iter()
                .map(|part| part.start_line..part.end_line)
                .collect();
            self.folding.own.set(editor, &all, &text);
            self.enforce_folds(editor, cx);
            editor.update(cx, |state, cx| {
                for part in new {
                    state.set_folded(part.start, true, cx);
                }
                let at = text.line_start_offset(last);
                state.set_selections(vec![(at..at, false)], cx);
            });
            return;
        }
        let left = own::without(&old, &selections, &text);
        self.folding.own.set(editor, &left, &text);
        editor.update(cx, |state, cx| {
            for part in old.iter().filter(|part| !left.contains(part)) {
                state.set_folded(part.start, false, cx);
            }
            let gone = |fold: &FoldRange| {
                let lines = fold.start_line..fold.end_line;
                old.contains(&lines) && !left.contains(&lines)
            };
            let mut folds = state.fold_candidates().to_vec();
            folds.retain(|fold| !gone(fold));
            state.apply_highlighter_fold_candidates(folds, cx);
            // The syntax finds again what these parts had covered.
            state.refresh(cx);
        });
        self.enforce_folds(editor, cx);
    }

    fn enforce_folds(&self, editor: &Entity<EditorState>, cx: &mut Context<Self>) {
        let mut sessions = self.folding.visible.iter();
        if let Some(session) = sessions.find(|session| session.editor == *editor) {
            session.enforce(&self.folding.own, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_open_fold_around_a_line_closes() {
        let ranges = [
            FoldRange::new(0, 6),
            FoldRange::new(1, 4),
            FoldRange::new(6, 8),
        ];
        let run = |id: &str, args: Value, closed: &[usize], line: usize| {
            let folds = Folds::new(&ranges, closed.iter().copied().collect());
            let args = serde_json::from_value(args).unwrap();
            folds.changes(id, &args, &[line], &BTreeMap::new())
        };
        let none = json!({});
        assert_eq!(
            run("editor.fold", none.clone(), &[], 2),
            BTreeMap::from([(1, true)])
        );
        assert_eq!(
            run("editor.fold", none.clone(), &[1], 1),
            BTreeMap::from([(0, true)])
        );
        assert_eq!(
            run("editor.unfold", none.clone(), &[1], 1),
            BTreeMap::from([(1, false)])
        );
        assert_eq!(
            run("editor.foldRecursively", none.clone(), &[1], 0),
            BTreeMap::from([(0, true)])
        );
        // What is around or inside of the fold of the line stays as it is.
        assert_eq!(
            run("editor.foldAllExcept", none.clone(), &[], 0),
            BTreeMap::from([(6, true)])
        );
        assert_eq!(
            run("editor.foldLevel1", none.clone(), &[1], 7),
            BTreeMap::from([(0, true)])
        );
        let up = json!({"levels": 2, "direction": "up", "selectionLines": [3]});
        assert_eq!(arguments("editor.fold", &up).unwrap().levels, Some(2.));
        assert_eq!(arguments("editor.foldAll", &up), None);
        assert_eq!(arguments("editor.fold", &json!({"levels": "2"})), None);
        assert_eq!(
            run("editor.fold", up, &[], 2),
            BTreeMap::from([(0, true), (1, true)])
        );
        assert_eq!(
            run("editor.fold", json!({"levels": 1}), &[1], 2),
            BTreeMap::new()
        );
    }

    #[test]
    fn the_arrow_turns_what_is_inside_or_beside() {
        let ranges = [(0, 9), (1, 4), (2, 3), (5, 8), (10, 14), (11, 13)];
        let ranges = ranges.map(|(start, end)| FoldRange::new(start, end));
        let press = |closed: &[usize], line, others| {
            let folds = Folds::new(&ranges, closed.iter().copied().collect());
            let changes = folds.pressed(line, others).into_iter();
            changes.collect::<Vec<_>>()
        };
        // Folds inside close first, and then the one that was clicked.
        assert_eq!(press(&[], 0, false), [(1, true), (2, true), (5, true)]);
        assert_eq!(press(&[1, 2, 5], 0, false), [(0, true)]);
        assert_eq!(press(&[0, 2], 0, false), [(0, false), (2, false)]);
        assert_eq!(press(&[], 2, false), [(2, true)]);
        // The first one is around the second one, not beside it.
        assert_eq!(press(&[], 1, true), [(5, true), (10, true), (11, true)]);
        assert_eq!(press(&[11], 1, true), [(11, false)]);
        assert_eq!(press(&[], 7, true), []);
    }

    #[test]
    fn invalid_provider_ranges_are_ignored_and_kinds_filter_commands() {
        let range = |start, end, kind: &str| host::FoldingRange {
            start,
            end,
            kind: Some(kind.to_owned()),
        };
        let ranges = Ranges::from_host(
            vec![
                range(0, 3, "region"),
                range(0, 2, "comment"),
                range(1, 2, "comment"),
                range(1, 3, "comment"),
                range(3, 10, "region"),
            ],
            4,
            5000,
        );
        assert_eq!(ranges.folds, [FoldRange::new(0, 3), FoldRange::new(1, 3)]);
        let folds = Folds::new(&ranges.folds, BTreeSet::from([0]));
        let run = |id: &str| folds.changes(id, &FoldArgs::default(), &[0], &ranges.kinds);
        assert_eq!(
            run("editor.foldAllBlockComments"),
            BTreeMap::from([(1, true)])
        );
        assert_eq!(
            run("editor.unfoldAllMarkerRegions"),
            BTreeMap::from([(0, false)])
        );
    }

    #[test]
    fn folding_bindings_parse_on_both_desktops() {
        for &(id, _, shortcut) in COMMANDS {
            if !is_command(id) {
                continue;
            }
            for step in shortcut.split_whitespace() {
                gpui::Keystroke::parse_with_os(step, gpui::OperatingSystem::Mac).unwrap();
                gpui::Keystroke::parse_with_os(
                    &step.replace("cmd-", "ctrl-"),
                    gpui::OperatingSystem::Windows,
                )
                .unwrap();
            }
        }
    }
}
