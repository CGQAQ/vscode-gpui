//! A Search Editor owns a query and a read-only result list. The only text
//! edits happen in the source documents, never in a synthetic text buffer.
use super::*;
mod arguments;
mod format;
mod opening;
mod results;
mod saved;
use crate::workspace::search::{EditorOptions, Match, Query, SourceLine};
use search::Search;

pub(super) use format::{Part, body};
pub(super) use opening::{Prior, opens};
pub(super) use results::{CLEAN, REMOVE};

pub(super) const NEW: &str = "search.action.openNewEditor";
pub(super) const OPEN: &str = "search.action.openEditor";
pub(super) const SIDE: &str = "search.action.openNewEditorToSide";
pub(super) const HANDOFF: &str = "search.action.openInEditor";
pub(super) const RERUN: &str = "rerunSearchEditorSearch";
pub(super) const FOCUS: &str = "search.action.focusQueryEditorWidget";
pub(super) const INCLUDE: &str = "search.action.focusFilesToInclude";
pub(super) const EXCLUDE: &str = "search.action.focusFilesToExclude";
pub(super) const CASE: &str = "toggleSearchEditorCaseSensitive";
pub(super) const WORD: &str = "toggleSearchEditorWholeWord";
pub(super) const REGEX: &str = "toggleSearchEditorRegex";
pub(super) const FILTERS: &str = "searchEditor.details";
pub(super) const CANCEL: &str = "searchEditor.cancel";
pub(super) const CONTEXT: &str = "toggleSearchEditorContextLines";
pub(super) const MORE: &str = "increaseSearchEditorContextLines";
pub(super) const LESS: &str = "decreaseSearchEditorContextLines";
pub(super) const ONLY_OPEN: &str = "searchEditor.onlyOpenEditors";
pub(super) const IGNORE: &str = "searchEditor.ignoreExcludeSettings";

pub(super) fn in_editor(cmd: &str) -> bool {
    matches!(
        cmd,
        RERUN
            | FOCUS
            | INCLUDE
            | EXCLUDE
            | CASE
            | WORD
            | REGEX
            | FILTERS
            | CANCEL
            | CONTEXT
            | MORE
            | LESS
            | ONLY_OPEN
            | IGNORE
            | REMOVE
            | CLEAN
    )
}

pub(super) fn handles(cmd: &str) -> bool {
    in_editor(cmd) || matches!(cmd, NEW | OPEN | SIDE | HANDOFF)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Row {
    File { first: usize, count: usize },
    Hit(usize),
    Context(usize),
    Snapshot { start: usize, end: usize },
}

#[derive(Clone, Copy)]
pub(super) enum Select {
    Highlight,
    Open,
    Beside,
}

fn result_rows(matches: &[Match], lines: &[SourceLine]) -> Vec<Row> {
    let mut rows = Vec::with_capacity(matches.len());
    let mut first = 0;
    let mut lines = lines.iter().enumerate().peekable();
    for file in matches.chunk_by(|a, b| a.path == b.path) {
        rows.push(Row::File {
            first,
            count: file.len(),
        });
        let mut hit = first;
        while let Some((index, line)) = lines.next_if(|(_, line)| line.file == first) {
            let before = hit;
            while hit < first + file.len() && matches[hit].start.line == line.number {
                rows.push(Row::Hit(hit));
                hit += 1;
            }
            if before == hit {
                rows.push(Row::Context(index));
            }
        }
        rows.extend((hit..first + file.len()).map(Row::Hit));
        first += file.len();
    }
    rows
}

fn next_row(rows: &[Row], current: Option<usize>, backwards: bool, wrap: bool) -> Option<usize> {
    let hit = |&i: &usize| matches!(rows[i], Row::Hit(_));
    let mut all = 0..rows.len();
    if backwards {
        (0..current.unwrap_or(rows.len()))
            .rev()
            .find(hit)
            .or_else(|| if wrap { all.rev().find(hit) } else { current })
    } else {
        (current.map_or(0, |i| i + 1)..rows.len())
            .find(hit)
            .or_else(|| if wrap { all.find(hit) } else { current })
    }
}

/// The rows on the screen, also those of which only a part is there.
pub(super) fn visible_rows(
    scroll: &UniformListScrollHandle,
    count: usize,
) -> std::ops::Range<usize> {
    let state = scroll.0.borrow();
    let Some(size) = state.last_item_size else {
        return 0..0;
    };
    let list = &state.base_handle;
    let height = size.contents.height / count.max(1) as f32;
    if height <= gpui::px(0.) {
        return 0..0;
    }
    let row = |y: gpui::Pixels| y / height;
    let top = -list.offset().y;
    let first = row(top).max(0.).floor() as usize;
    let end = row(top + list.bounds().size.height).ceil().max(0.) as usize;
    first.min(count)..end.min(count)
}

fn title(query: &str) -> String {
    if query.is_empty() {
        return "Search".to_owned();
    }
    let mut chars = query.chars().map(|c| if c.is_control() { ' ' } else { c });
    let mut label = format!("Search: {}", chars.by_ref().take(40).collect::<String>());
    if chars.next().is_some() {
        label.push('…');
    }
    label
}

pub(super) struct Editor {
    pub title: String,
    pub search: Search,
    pub focus: FocusHandle,
    pub last_input: Option<FocusHandle>,
    pub rows: Vec<Row>,
    pub selected: Option<usize>,
    pub scroll: UniformListScrollHandle,
    pub cancelled: bool,
    /// The fields are filled in, but nobody searched yet.
    pub waiting: bool,
    pub dirty: bool,
    pub snapshot: bool,
    pub lines: Vec<SourceLine>,
    pub overflow: bool,
    saved: Option<document::FileContents>,
    prior_context: usize,
    /// Some results were taken away. A search brings them back, so only a
    /// person starts it.
    trimmed: bool,
    /// The current search ends in the results.
    to_results: bool,
    window: gpui::AnyWindowHandle,
    #[cfg(feature = "smoke")]
    pub bounds: Vec<gpui::Bounds<gpui::Pixels>>,
}

impl Editor {
    fn new(query: Query, w: &mut Window, cx: &mut Context<Workbench>) -> Self {
        let title = query
            .editor
            .as_ref()
            .unwrap()
            .path
            .as_deref()
            .map(name)
            .unwrap_or_else(|| title(&query.term));
        Self {
            title,
            search: Search::from_query(query, w, cx),
            focus: cx.focus_handle().tab_stop(true),
            last_input: None,
            rows: vec![],
            selected: None,
            scroll: UniformListScrollHandle::new(),
            cancelled: false,
            waiting: false,
            dirty: false,
            snapshot: false,
            lines: Vec::new(),
            saved: None,
            prior_context: 1,
            trimmed: false,
            to_results: false,
            window: w.window_handle(),
            overflow: false,
            #[cfg(feature = "smoke")]
            bounds: vec![],
        }
    }
    pub fn id(&self) -> u64 {
        self.search.id()
    }

    pub fn focus_target(&self, cx: &gpui::App) -> FocusHandle {
        if let Some(input) = &self.last_input {
            input.clone()
        } else if self.selected.is_some() {
            self.focus.clone()
        } else {
            self.search.query.focus_handle(cx)
        }
    }

    pub fn options(&self) -> &EditorOptions {
        self.search.editor.as_ref().unwrap()
    }

    pub fn path(&self) -> Option<&Path> {
        self.options().path.as_deref()
    }

    pub fn snapshot_line(&self, start: usize, end: usize) -> Option<&str> {
        self.saved.as_ref()?.text.get(start..end)
    }

    pub fn index_results(&mut self, lines: Option<Vec<SourceLine>>) {
        self.overflow = lines.is_none() && !self.search.matches.is_empty();
        self.lines = lines.unwrap_or_default();
        self.rows = result_rows(&self.search.matches, &self.lines);
    }

    fn change_context(&mut self, cmd: &str) {
        let options = self.search.editor.as_mut().unwrap();
        let old = options.context;
        options.context = match cmd {
            MORE => old.saturating_add(1),
            LESS => old.saturating_sub(1),
            CONTEXT if old == 0 => self.prior_context.max(1),
            CONTEXT => 0,
            ONLY_OPEN => {
                self.search.only_open ^= true;
                old
            }
            IGNORE => {
                self.search.ignore_excludes ^= true;
                old
            }
            _ => old,
        };
        if old != 0 {
            self.prior_context = old;
        }
    }

    fn focus_input(&mut self, cmd: &str, w: &mut Window, cx: &mut Context<Workbench>) {
        let field = match cmd {
            INCLUDE => &self.search.include,
            EXCLUDE => &self.search.exclude,
            _ => &self.search.query,
        };
        self.search.filters |= cmd != FOCUS;
        let focus = field.focus_handle(cx);
        self.last_input = Some(focus.clone());
        w.focus(&focus, cx);
    }

    fn select(&mut self, row: usize, w: &mut Window, cx: &mut Context<Workbench>) {
        self.selected = Some(row);
        self.last_input = None;
        self.scroll.scroll_to_item(row, ScrollStrategy::Nearest);
        w.focus(&self.focus, cx);
        cx.notify();
    }
}

impl Workbench {
    pub(super) fn search_editor_mut(&mut self, id: u64) -> Option<&mut Editor> {
        self.tabs.iter_mut().find_map(|tab| match tab {
            Tab::Search(page) if page.id() == id => Some(page.as_mut()),
            _ => None,
        })
    }

    pub(super) fn search_editor_command(
        &mut self,
        cmd: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if opens(cmd) {
            return self.open_search_with(cmd, &Value::Null, w, cx);
        }
        if in_editor(cmd) {
            let Some(Tab::Search(page)) = self.tabs.get_mut(self.active) else {
                return;
            };
            let id = page.id();
            match cmd {
                FOCUS | INCLUDE | EXCLUDE => page.focus_input(cmd, w, cx),
                FILTERS => {
                    page.search.filters = !page.search.filters;
                    if !page.search.filters {
                        page.focus_input(FOCUS, w, cx);
                    }
                }
                REMOVE => {
                    if page.remove_file() {
                        self.sync_tabs();
                    }
                }
                CLEAN => {
                    page.dirty = false;
                    self.sync_tabs();
                }
                CANCEL if page.search.searching => {
                    page.search.cancel();
                    page.cancelled = true;
                    page.to_results = false;
                }
                CASE | WORD | REGEX | RERUN | CONTEXT | MORE | LESS | ONLY_OPEN | IGNORE => {
                    match cmd {
                        CASE => page.search.case ^= true,
                        WORD => page.search.word ^= true,
                        REGEX => page.search.regex ^= true,
                        CONTEXT | MORE | LESS | ONLY_OPEN | IGNORE => page.change_context(cmd),
                        _ => {}
                    }
                    self.search_again(id, false, None, cx);
                }
                _ => return,
            }
            cx.notify();
            return;
        }

        self.open_search_editor(self.search.settings(cx), self.copied_lines(), w, cx);
    }

    /// Continue a search of the sidebar.
    pub(super) fn open_search_editor(
        &mut self,
        mut query: Query,
        context: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        query.replace = None;
        query.editor = Some(EditorOptions {
            context,
            path: None,
        });
        let id = self.add_search_editor(query, false, false, w, cx);
        self.search_again(id, false, None, cx);
    }

    pub(super) fn reopen_search_editor(
        &mut self,
        query: Query,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = self.add_search_editor(query, false, false, w, cx);
        self.rerun_search_editor(id, cx);
    }

    /// Add a tab for a search that did not start yet.
    pub(super) fn add_search_editor(
        &mut self,
        query: Query,
        details: bool,
        beside: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> u64 {
        let mut page = Editor::new(query, w, cx);
        page.search.filters |= details;
        let id = page.id();
        self.tabs.push(Tab::Search(Box::new(page)));
        self.place_tab(
            self.tabs.len() - 1,
            host::Placement {
                column: beside.then_some(-2),
                preview: Some(false),
                ..Default::default()
            },
            w,
            cx,
        );
        id
    }

    pub(super) fn search_editor_changed(
        &mut self,
        id: u64,
        typed: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.name_search_editor(id, w, cx);
        self.search_again(id, typed, None, cx);
    }

    fn name_search_editor(&mut self, id: u64, w: &mut Window, cx: &mut Context<Self>) {
        let Some(page) = self.search_editor_mut(id) else {
            return;
        };
        let label = title(&page.search.query.read(cx).value());
        if page.path().is_none() && page.title != label {
            page.title = label;
            self.title(w);
        }
    }

    fn rerun_search_editor(&mut self, id: u64, cx: &mut Context<Self>) {
        self.restart_search_editor(id, false, cx);
    }

    fn restart_search_editor(&mut self, id: u64, typed: bool, cx: &mut Context<Self>) {
        let Some(page) = self.search_editor_mut(id) else {
            return;
        };
        page.dirty = page.path().is_some();
        page.snapshot = false;
        page.trimmed = false;
        page.overflow = false;
        page.lines.clear();
        page.selected = None;
        page.rows.clear();
        page.cancelled = false;
        page.waiting = false;
        page.scroll = UniformListScrollHandle::new();
        let saved = page.dirty;
        if saved {
            if let Some(ix) = self.search_editor_index(id) {
                self.keep_preview(ix, cx);
            }
            self.sync_tabs();
        }
        if let Some(page) = self.search_editor_mut(id) {
            let query = page.search.settings(cx);
            self.start_query(id, query, typed, cx);
        }
    }

    pub(super) fn refresh_search_editors(&mut self, cx: &mut Context<Self>) {
        let editors = self
            .tabs
            .iter()
            .filter_map(|tab| match tab {
                Tab::Search(page)
                    if !(page.cancelled || page.waiting || page.snapshot || page.trimmed) =>
                {
                    Some(page.id())
                }
                _ => None,
            })
            .collect::<Vec<_>>();
        for id in editors {
            self.rerun_search_editor(id, cx);
        }
    }

    pub(super) fn recent_search_editor(&self) -> Option<usize> {
        let order = self.groups.editor_order(editor_switch::Order::Recent);
        (order.into_iter()).find(|&ix| matches!(self.tabs[ix], Tab::Search(_)))
    }

    /// Go to the next match if a Search Editor is in front.
    pub(super) fn step_search_editor(
        &mut self,
        back: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(Tab::Search(page)) = self.tabs.get_mut(self.active) else {
            return false;
        };
        if let Some(row) = next_row(&page.rows, page.selected, back, true) {
            page.select(row, w, cx);
        }
        true
    }

    pub(super) fn search_editor_key(
        &mut self,
        event: &gpui::Keystroke,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(Tab::Search(page)) = self.tabs.get_mut(self.active) else {
            return false;
        };
        let in_list = page.focus.is_focused(w);
        if !in_list
            && (!page.search.focused(w, cx)
                || [
                    &page.search.query,
                    &page.search.include,
                    &page.search.exclude,
                ]
                .iter()
                .any(|input| input.read(cx).is_composing()))
        {
            return false;
        }
        let key = event.key.as_str();
        let modifiers = event.modifiers;
        let plain = modifiers == Default::default();
        let beside = modifiers == gpui::Modifiers::secondary_key(cx);
        let mut toggle = gpui::Modifiers::alt();
        toggle.platform = cfg!(target_os = "macos");
        let mut removes = gpui::Modifiers::secondary_key(cx);
        removes.shift = true;
        match key {
            "backspace" if in_list && modifiers == removes => {
                self.search_editor_command(REMOVE, w, cx);
            }
            "l" if modifiers == toggle => self.search_editor_command(CONTEXT, w, cx),
            "=" if modifiers == gpui::Modifiers::alt() => self.search_editor_command(MORE, w, cx),
            "-" if modifiers == gpui::Modifiers::alt() => self.search_editor_command(LESS, w, cx),
            "escape" if plain && page.search.searching => self.search_editor_command(CANCEL, w, cx),
            "escape" if plain && in_list => self.search_editor_command(FOCUS, w, cx),
            "enter" if in_list && (plain || beside) => {
                let Some(row) = page.selected else {
                    return false;
                };
                let (id, generation) = (page.id(), page.search.generation);
                let action = if beside { Select::Beside } else { Select::Open };
                self.select_search_result(id, generation, row, action, w, cx);
            }
            "up" | "down" | "home" | "end" | "f4"
                if (plain || (key == "f4" && modifiers == gpui::Modifiers::shift()))
                    && (in_list || matches!(key, "down" | "up" | "f4")) =>
            {
                let current = if matches!(key, "home" | "end") {
                    None
                } else {
                    page.selected
                };
                let backwards = matches!(key, "up" | "end") || modifiers.shift;
                let Some(row) = next_row(&page.rows, current, backwards, key == "f4") else {
                    return false;
                };
                page.select(row, w, cx);
            }
            _ => return false,
        }
        true
    }

    pub(super) fn select_search_result(
        &mut self,
        id: u64,
        generation: u64,
        row: usize,
        action: Select,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(Tab::Search(page)) = self.tabs.get_mut(self.active) else {
            return;
        };
        if page.id() != id || page.search.generation != generation {
            return;
        }
        let Some(Row::Hit(index)) = page.rows.get(row).copied() else {
            return;
        };
        page.select(row, w, cx);
        if matches!(action, Select::Highlight) {
            return;
        }
        let hit = page.search.matches[index].clone();
        if self.workspace.project.folder(&hit.path).is_none()
            || workspace::canonicalize(&hit.path).ok().as_ref() != Some(&hit.path)
        {
            self.rerun_search_editor(id, cx);
            self.message(
                "warn",
                "This file has moved. Refreshing search results.",
                cx,
            );
            return;
        }
        let placement = host::Placement {
            preview: Some(false),
            column: matches!(action, Select::Beside).then_some(-2),
            ..Default::default()
        };
        // A stale result must not take focus from a newer unsaved draft.
        let buffer = self.index(&hit.path).and_then(|ix| self.tabs[ix].doc());
        if buffer.is_some_and(|doc| !hit.matches_text(&doc.text)) {
            self.rerun_search_editor(id, cx);
            self.message("warn", "The source changed. Refreshing search results.", cx);
            return;
        }
        let verified = buffer.is_some();
        if let Some(ix) = self.open_file_as(&hit.path, None, false, placement, w, cx) {
            if let Some(doc) = self.tabs.get(ix).and_then(Tab::doc)
                && (verified || hit.matches_text(&doc.text))
            {
                self.set_selection(ix, hit.start, hit.end, cx);
            } else {
                self.rerun_search_editor(id, cx);
                self.message("warn", "The source changed. Refreshing search results.", cx);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::search::{Buffers, find};
    use std::fs;

    #[test]
    fn keyboard_navigation_skips_headers_and_cycles_only_for_find_next() {
        let rows = [
            Row::File { first: 0, count: 1 },
            Row::Hit(0),
            Row::File { first: 1, count: 2 },
            Row::Hit(1),
            Row::Hit(2),
        ];
        assert_eq!(next_row(&[], None, false, true), None);
        assert_eq!(next_row(&rows, None, false, false), Some(1));
        assert_eq!(next_row(&rows, None, true, false), Some(4));
        assert_eq!(next_row(&rows, Some(1), false, false), Some(3));
        assert_eq!(next_row(&rows, Some(3), true, false), Some(1));
        assert_eq!(next_row(&rows, Some(1), true, false), Some(1));
        assert_eq!(next_row(&rows, Some(1), true, true), Some(4));
        assert_eq!(next_row(&rows, Some(4), false, true), Some(1));
    }

    #[test]
    fn rows_preserve_distinct_matches_and_detect_stale_drafts() -> anyhow::Result<()> {
        let temp = tempfile::tempdir()?;
        let root = workspace::canonicalize(temp.path())?;
        let path = root.join("example.txt");
        fs::write(&path, "unchanged on disk")?;
        let draft = "😀 word word";
        let buffers = Buffers::from([(path, (7, draft.into()))]);
        let query = Query {
            term: "word".to_owned(),
            ..Default::default()
        };
        let hits = find(&root, &query, &buffers, || false)?.hits;
        assert_eq!(
            result_rows(&hits, &[]),
            [Row::File { first: 0, count: 2 }, Row::Hit(0), Row::Hit(1)]
        );
        assert_eq!((hits[0].start.character, hits[1].start.character), (3, 8));
        assert!(hits[1].matches_text(draft));
        assert!(!hits[1].matches_text("word word"));
        Ok(())
    }
}
