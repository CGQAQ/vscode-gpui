//! Native folds belong to the editor display map. Language providers can
//! replace its syntax candidates for a specific document version.
use super::*;
use gpui::App;
use gpui_kit::component::input::{FoldRange, RopeExt};
use std::{
    collections::{BTreeSet, HashSet},
    rc::Rc,
};

#[derive(Default)]
pub(super) struct Folding {
    providers: bool,
    sequence: u64,
    visible: Vec<Session>,
    /// Their ranges count until there are new ones.
    earlier: Vec<Session>,
    /// Editors whose imports were folded once.
    imports: HashSet<gpui::EntityId>,
}

#[derive(Clone, Copy, PartialEq)]
struct Options {
    enabled: bool,
    indent: bool,
    size: usize,
    limit: usize,
}

impl Options {
    fn for_doc(doc: &Document, settings: &settings::Settings) -> Self {
        let get = |key| settings.at(doc.path.as_deref(), key, doc.language());
        Self {
            enabled: get("editor.folding") != false,
            indent: get("editor.foldingStrategy") == "indentation",
            size: doc.indent.tab_size,
            limit: get("editor.foldingMaximumRegions")
                .as_u64()
                .unwrap_or(5000)
                .clamp(1, 65535) as usize,
        }
    }
}

struct Session {
    id: u64,
    editor: Entity<EditorState>,
    path: Option<PathBuf>,
    version: u64,
    language: String,
    options: Options,
    _timer: Option<Task<()>>,
    ranges: Option<Rc<Ranges>>,
    pending: bool,
    queued: Option<(String, (Pos, Pos))>,
}

impl Session {
    fn matches(&self, doc: &Document) -> bool {
        self.editor == doc.editor
            && self.path.as_deref() == doc.key()
            && self.version == doc.version
            && self.language == doc.language()
    }

    /// Whether the lines can be folded without a language provider.
    fn is_local(&self) -> bool {
        self.options.indent || self.language == "plaintext"
    }

    fn cancel(&self, host: Option<&Host>) {
        if self.pending
            && let Some(host) = host
        {
            host.send(json!({"type":"dismissFolding", "session":self.id}));
        }
    }

    fn enforce(&self, cx: &mut Context<Workbench>) {
        // A background syntax parse can complete after the provider. Keep the
        // provider authoritative, including when it explicitly returned [].
        if let Some(ranges) = &self.ranges
            && self.editor.read(cx).fold_candidates() != ranges.folds
        {
            self.editor.update(cx, |state, cx| ranges.apply(state, cx));
        }
    }
}

/// Keep code folded while the editor looks for the lines to fold again. It does
/// that when hints or colors change, and it opens the folds it did not find.
pub(super) fn keep(
    state: &Entity<EditorState>,
    ranges: Option<Rc<Ranges>>,
    cx: &App,
) -> impl IntoElement + use<> {
    let (state, folds) = (state.clone(), tracked::Folds::capture(state.read(cx)));
    gpui::canvas(
        move |_, _, cx| {
            state.update(cx, |state, cx| {
                if let Some(ranges) =
                    ranges.filter(|ranges| state.fold_candidates() != ranges.folds)
                {
                    ranges.apply(state, cx);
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

    fn apply(&self, state: &mut EditorState, cx: &mut Context<EditorState>) {
        // GPUI keys a fold by its header. Reapply open/closed state when a
        // refreshed provider moves the end of an already collapsed region.
        let changed: Vec<_> = state
            .display_map()
            .folded_ranges()
            .iter()
            .filter(|old| {
                self.folds
                    .binary_search_by_key(&old.start_line, |r| r.start_line)
                    .is_ok_and(|i| self.folds[i].end_line != old.end_line)
            })
            .map(|r| r.start_line)
            .collect();
        for &line in &changed {
            state.set_folded(line, false, cx);
        }
        state.apply_highlighter_fold_candidates(self.folds.clone(), cx);
        for line in changed {
            state.set_folded(line, true, cx);
        }
    }
}

// Untitled buffers and windows without an extension host still have a local
// indentation strategy. Empty lines at the end of a block remain visible.
pub(super) fn indent_candidates(text: &str, size: usize) -> Vec<FoldRange> {
    indentation(
        text,
        Options {
            enabled: true,
            indent: true,
            size: size.max(1),
            limit: 65535,
        },
    )
    .folds
}

fn indentation(text: &str, options: Options) -> Ranges {
    let mut ranges = Ranges::default();
    let mut stack: Vec<(usize, usize)> = vec![];
    let mut previous = None;
    let mut end = 0;
    for (line, content) in text.split('\n').enumerate() {
        let mut width = 0;
        let mut empty = true;
        for byte in content.bytes() {
            match byte {
                b' ' => width += 1,
                b'\t' => width += options.size - width % options.size,
                b'\r' => {}
                _ => {
                    empty = false;
                    break;
                }
            }
        }
        if empty {
            continue;
        }
        while let Some(&(indent, index)) = stack.last() {
            if indent < width {
                break;
            }
            ranges.folds[index].end_line = end;
            stack.pop();
        }
        if let Some((header, indent)) = previous
            && width > indent
            && ranges.folds.len() < options.limit
        {
            stack.push((indent, ranges.folds.len()));
            ranges.folds.push(FoldRange::new(header, line + 1));
        }
        previous = Some((line, width));
        end = line + 1;
    }
    for (_, index) in stack {
        ranges.folds[index].end_line = end;
    }
    ranges
}

impl Workbench {
    pub(super) fn fold_ranges(&self, editor: &Entity<EditorState>) -> Option<Rc<Ranges>> {
        let mut sessions = self.folding.visible.iter();
        let session = sessions.find(|session| session.editor == *editor)?;
        session.ranges.clone().filter(|_| session.options.enabled)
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
        let docs = (0..self.groups.len())
            .filter_map(|group| {
                let tab = self.tabs.get(self.groups.selected(group)?)?;
                // Notebooks fold whole cells.
                let doc = tab.open_text().filter(|_| tab.editor().is_some())?;
                let mut options = Options::for_doc(doc, &self.settings);
                // Its lines stay next to those of the other editors.
                let key = doc.editor.entity_id().as_u64();
                options.enabled &= !self.git_merges.contains_key(&key);
                Some((doc, options))
            })
            .collect::<Vec<_>>();
        self.folding.visible.retain(|s| {
            if docs
                .iter()
                .any(|(doc, options)| s.options == *options && s.matches(doc))
            {
                return true;
            }
            s.cancel(self.host.as_ref());
            if docs
                .iter()
                .any(|(doc, options)| s.matches(doc) && s.options != *options)
            {
                s.editor.update(cx, |state, cx| state.refresh(cx));
            }
            false
        });

        let earlier = std::mem::take(&mut self.folding.earlier);
        for (doc, options) in docs {
            if let Some(session) = self.folding.visible.iter().find(|s| s.matches(doc)) {
                session.enforce(cx);
                continue;
            }
            self.folding.sequence += 1;
            let id = self.folding.sequence;
            doc.editor
                .update(cx, |s, cx| s.set_folding(options.enabled, w, cx));
            let provider = options.enabled
                && !options.indent
                && self.folding.providers
                && self.host.is_some()
                && doc.key().is_some();
            let local = options.enabled && (options.indent || doc.language() == "plaintext");
            let timer = (local || provider).then(|| {
                let text = doc.text.clone();
                cx.spawn(async move |owner, cx| {
                    cx.background_executor().timer(Duration::from_millis(120)).await;
                    let fallback = if local {
                        Some(cx.background_spawn(async move { indentation(&text, options) }).await)
                    } else {
                        None
                    };
                    let _ = owner.update(cx, |app, cx| {
                        let Some(s) = app.folding.visible.iter_mut().find(|s| s.id == id) else {
                            return;
                        };
                        if let Some(ranges) = fallback {
                            s.ranges = Some(Rc::new(ranges));
                            s.enforce(cx);
                        }
                        if provider && let Some(host) = &app.host {
                            host.send(json!({"type":"foldingRanges","session":id,"path":s.path,"version":s.version}));
                        }
                    });
                })
            });
            let mut earlier = earlier.iter();
            let earlier = earlier.find(|s| s.options == options && s.matches(doc));
            self.folding.visible.push(Session {
                id,
                editor: doc.editor.clone(),
                version: doc.version,
                language: doc.language().to_owned(),
                path: doc.key().map(Path::to_owned),
                options,
                _timer: timer,
                ranges: earlier.and_then(|session| session.ranges.clone()),
                pending: provider,
                queued: None,
            });
        }
    }

    pub(super) fn receive_folding(
        &mut self,
        id: u64,
        path: &Path,
        version: u64,
        items: Option<Vec<host::FoldingRange>>,
        cx: &mut Context<Self>,
    ) {
        let Some(ix) = self.key_index(path) else {
            return;
        };
        let Some(doc) = self.tabs[ix].open_text() else {
            return;
        };
        let Some(session) = self
            .folding
            .visible
            .iter_mut()
            .find(|s| s.id == id && s.version == version && s.matches(doc))
        else {
            return;
        };
        session.pending = false;
        if let Some(items) = items {
            let count = doc.editor.read(cx).text().lines_len();
            let ranges = Ranges::from_host(items, count, session.options.limit);
            session.ranges = Some(Rc::new(ranges));
            session.enforce(cx);
            let wanted = self.settings.at(
                doc.path.as_deref(),
                "editor.foldingImportsByDefault",
                doc.language(),
            );
            if wanted == true && !self.folding.imports.contains(&doc.editor.entity_id()) {
                let ranges = session.ranges.as_ref().unwrap();
                let imports = ranges.imports(doc.editor.read(cx));
                if !imports.is_empty() {
                    self.folding.imports.insert(doc.editor.entity_id());
                    doc.editor.update(cx, |state, cx| {
                        for line in imports {
                            state.set_folded(line, true, cx);
                        }
                    });
                }
            }
        } else if !session.is_local() && session.ranges.take().is_some() {
            // The provider is gone. The syntax decides again.
            doc.editor.update(cx, |state, cx| state.refresh(cx));
        }
        if let Some((command, selection)) = session.queued.take()
            && ix == self.active
            && selection == doc.current_selection(cx)
        {
            session.run(&command, doc, cx);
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
}

fn contains(range: &FoldRange, line: usize) -> bool {
    range.start_line <= line && line < range.end_line
}

fn changes(
    id: &str,
    candidates: &[FoldRange],
    folded: &BTreeSet<usize>,
    lines: &[usize],
    kinds: Option<&BTreeMap<usize, String>>,
) -> BTreeMap<usize, bool> {
    let mut updates = BTreeMap::new();
    let fold = !id.starts_with("editor.unfold");
    let kind = match id {
        "editor.foldAllBlockComments" => Some("comment"),
        "editor.foldAllMarkerRegions" | "editor.unfoldAllMarkerRegions" => Some("region"),
        "editor.toggleImportFold" => Some("imports"),
        _ => None,
    };
    if let Some(kind) = kind {
        let starts = kinds
            .into_iter()
            .flatten()
            .filter(|(_, value)| value.as_str() == kind)
            .map(|(&line, _)| line);
        let collapse = if kind == "imports" {
            !starts.clone().any(|line| folded.contains(&line))
        } else {
            fold
        };
        updates.extend(starts.map(|line| (line, collapse)));
    } else if id.ends_with("AllExcept") {
        for range in candidates {
            if !lines.iter().any(|&line| contains(range, line)) {
                updates.insert(range.start_line, fold);
            }
        }
    } else {
        let recursive = id.ends_with("Recursively");
        let toggle = id.starts_with("editor.toggle");
        for &line in lines {
            let Some(root) = candidates.iter().rev().find(|r| {
                contains(r, line) && (toggle || recursive || folded.contains(&r.start_line) != fold)
            }) else {
                continue;
            };
            let collapse = if toggle {
                !folded.contains(&root.start_line)
            } else {
                fold
            };
            updates.insert(root.start_line, collapse);
            if recursive {
                for range in candidates {
                    if range.start_line > root.start_line && range.end_line <= root.end_line {
                        updates.insert(range.start_line, collapse);
                    }
                }
            }
        }
    }
    updates
}

fn apply_command(
    id: &str,
    state: &mut EditorState,
    kinds: Option<&BTreeMap<usize, String>>,
    cx: &mut Context<EditorState>,
) {
    match id {
        "editor.foldAll" => state.fold_all(cx),
        "editor.unfoldAll" => state.unfold_all(cx),
        _ => {
            if let Some(level) = id
                .strip_prefix("editor.foldLevel")
                .and_then(|n| n.parse::<usize>().ok())
            {
                state.fold_at_level(level, cx);
            } else {
                let folded = state
                    .display_map()
                    .folded_ranges()
                    .iter()
                    .map(|r| r.start_line)
                    .collect();
                let lines = state
                    .selections()
                    .iter()
                    .map(|(range, reversed)| {
                        state
                            .text()
                            .offset_to_point(if *reversed { range.start } else { range.end })
                            .row
                    })
                    .collect::<Vec<_>>();
                for (line, fold) in changes(id, state.fold_candidates(), &folded, &lines, kinds) {
                    state.set_folded(line, fold, cx);
                }
            }
        }
    }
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
    fn run(&mut self, id: &str, doc: &Document, cx: &mut Context<Workbench>) {
        let empty = self.editor.read(cx).fold_candidates().is_empty();
        // A shortcut can arrive before a language provider's first result.
        // Replay only in the same document, at the same selection.
        if self.pending && empty && self.ranges.is_none() {
            self.queued = Some((id.to_owned(), doc.current_selection(cx)));
            return;
        }
        if self.ranges.is_none() && (self.options.indent || empty) {
            let fallback = indentation(&doc.text, self.options);
            self.editor
                .update(cx, |state, cx| fallback.apply(state, cx));
        }
        let kinds = self.ranges.as_ref().map(|r| &r.kinds);
        self.editor
            .update(cx, |state, cx| apply_command(id, state, kinds, cx));
    }
}

impl Workbench {
    pub(super) fn fold_command(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        self.sync_folding(w, cx);
        let Some(doc) = self.tabs.get(self.active).and_then(Tab::open_text) else {
            return;
        };
        let Some(session) = self
            .folding
            .visible
            .iter_mut()
            .find(|s| s.matches(doc) && s.options.enabled)
        else {
            return;
        };
        session.run(id, doc, cx);
        self.focus_editor(w, cx);
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn options() -> Options {
        Options {
            enabled: true,
            indent: true,
            size: 4,
            limit: 5000,
        }
    }

    #[test]
    fn indentation_handles_tabs_nested_regions_and_trailing_blank_lines() {
        let ranges = indentation("head\n\tsub\n\t  code\n\n\tnext\n\nend\n", options());
        assert_eq!(
            ranges.folds,
            vec![FoldRange::new(0, 5), FoldRange::new(1, 3)]
        );
        let limited = indentation(
            "head\n child\n  leaf",
            Options {
                limit: 1,
                ..options()
            },
        );
        assert_eq!(limited.folds, [FoldRange::new(0, 3)]);
        assert!(indentation("a\nb\nc", options()).folds.is_empty());
    }

    #[test]
    fn cursor_finds_innermost_block_parent_and_recursive_children() {
        let mut ranges = vec![
            FoldRange::new(0, 6),
            FoldRange::new(1, 4),
            FoldRange::new(6, 8),
        ];
        let mut folded = BTreeSet::new();
        let fold = changes("editor.fold", &ranges, &folded, &[2], None);
        assert_eq!(fold, BTreeMap::from([(1, true)]));
        folded.insert(1);
        assert_eq!(
            changes("editor.fold", &ranges, &folded, &[1], None),
            BTreeMap::from([(0, true)])
        );
        assert_eq!(
            changes("editor.unfold", &ranges, &folded, &[1], None),
            BTreeMap::from([(1, false)])
        );
        assert_eq!(
            changes("editor.foldRecursively", &ranges, &folded, &[0], None),
            BTreeMap::from([(0, true), (1, true)])
        );
        assert_eq!(
            changes("editor.foldAllExcept", &ranges, &folded, &[2], None),
            BTreeMap::from([(6, true)])
        );
        ranges.clear();
        assert!(changes("editor.toggleFold", &ranges, &folded, &[0], None).is_empty());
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
        assert_eq!(
            changes(
                "editor.foldAllBlockComments",
                &ranges.folds,
                &BTreeSet::new(),
                &[0],
                Some(&ranges.kinds)
            ),
            BTreeMap::from([(1, true)])
        );
        assert_eq!(
            changes(
                "editor.unfoldAllMarkerRegions",
                &ranges.folds,
                &BTreeSet::new(),
                &[0],
                Some(&ranges.kinds)
            ),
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
