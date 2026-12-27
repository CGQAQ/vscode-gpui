//! Commands of the Search view: its header, its menu and its keys.
use super::{
    history::History,
    results::{Item, Row},
    *,
};
use crate::workbench::menus::{
    items::{Fact, flag},
    rows::RowMenu,
};
use crate::workspace::search::cells::Filters;
use gpui::App;
use serde::{Deserialize, Serialize};
use std::ops::Range;

pub(in crate::workbench) const FIND: &str = "search";
pub(in crate::workbench) const REPLACING: &str = "search.replace";
pub(in crate::workbench) const EXCLUDES: &str = "search.toggleExcludes";
pub(in crate::workbench) const ONLY_OPEN: &str = "search.toggleOnlyOpenEditors";
pub(in crate::workbench) const VIEW: &str = "workbench.view.search";
pub(in crate::workbench) const REFRESH: &str = "search.action.refreshSearchResults";
pub(in crate::workbench) const CLEAR: &str = "search.action.clearSearchResults";
pub(in crate::workbench) const TREE: &str = "search.action.viewAsTree";
pub(in crate::workbench) const LIST: &str = "search.action.viewAsList";
pub(in crate::workbench) const COLLAPSE: &str = "search.action.collapseSearchResults";
pub(in crate::workbench) const EXPAND: &str = "search.action.expandSearchResults";
pub(in crate::workbench) const CLEAR_HISTORY: &str = "search.action.clearHistory";
pub(in crate::workbench) const FOCUS_LIST: &str = "search.action.focusSearchList";
pub(in crate::workbench) const NEXT: &str = "search.action.focusNextSearchResult";
pub(in crate::workbench) const PREVIOUS: &str = "search.action.focusPreviousSearchResult";
pub(in crate::workbench) const ON_TYPE: &str = "workbench.action.toggleSearchOnType";
pub(in crate::workbench) const FROM_VIEW: &str = "search.action.openNewEditorFromView";
pub(in crate::workbench) const NEXT_INPUT: &str = "search.focus.nextInputBox";
pub(in crate::workbench) const PREVIOUS_INPUT: &str = "search.focus.previousInputBox";
pub(in crate::workbench) const FROM_RESULTS: &str = "search.action.focusSearchFromResults";
pub(in crate::workbench) const OPEN: &str = "search.action.openResult";
pub(in crate::workbench) const OPEN_SIDE: &str = "search.action.openResultToSide";
pub(in crate::workbench) const CURSORS: &str = "addCursorsAtSearchResults";
pub(in crate::workbench) const CLOSE_REPLACE: &str = "closeReplaceInFilesWidget";
pub(in crate::workbench) const CASE: &str = "toggleSearchCaseSensitive";
pub(in crate::workbench) const WORD: &str = "toggleSearchWholeWord";
pub(in crate::workbench) const REGEX: &str = "toggleSearchRegex";
pub(in crate::workbench) const PRESERVE: &str = "toggleSearchPreserveCase";
pub(in crate::workbench) const DETAILS: &str = "workbench.action.search.toggleQueryDetails";
pub(in crate::workbench) const REMOVE: &str = "search.action.remove";
pub(in crate::workbench) const REPLACE: &str = "search.action.replace";
pub(in crate::workbench) const REPLACE_FILE: &str = "search.action.replaceAllInFile";
pub(in crate::workbench) const REPLACE_FOLDER: &str = "search.action.replaceAllInFolder";
pub(in crate::workbench) const COPY: &str = "search.action.copyMatch";
pub(in crate::workbench) const COPY_PATH: &str = "search.action.copyPath";
pub(in crate::workbench) const COPY_ALL: &str = "search.action.copyAll";
pub(in crate::workbench) const RESTRICT: &str = "search.action.restrictSearchToFolder";
pub(in crate::workbench) const EXCLUDE: &str = "search.action.excludeFromSearch";
pub(in crate::workbench) const INCLUDE_TYPE: &str = "search.action.includeFileTypeInSearch";
pub(in crate::workbench) const EXCLUDE_TYPE: &str = "search.action.excludeFileTypeFromSearch";
pub(in crate::workbench) const EXPAND_ALL: &str = "search.action.expandRecursively";
pub(in crate::workbench) const EDITOR: &str = "search.action.focusActiveEditor";
pub(in crate::workbench) const REVEAL: &str = "search.action.revealInSideBar";
pub(in crate::workbench) const ANYWHERE: &str = "filesExplorer.findInWorkspace";

/// What a window remembers about this view.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(in crate::workbench) struct Memory {
    #[serde(skip_serializing_if = "History::is_empty")]
    history: History,
    #[serde(skip_serializing_if = "Option::is_none")]
    tree: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    editor: Option<search_editor::Prior>,
    #[serde(skip_serializing_if = "Option::is_none")]
    cells: Option<Filters>,
}

/// Look in some parts of notebooks or not, by its place in the menu.
#[derive(Clone, Debug, PartialEq, gpui::Action)]
#[action(no_json)]
pub(in crate::workbench) struct FilterCells(pub usize);

impl Memory {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// Commands of the header, which the command palette offers.
const SHOWN: &[&str] = &[
    FIND,
    REPLACING,
    EXCLUDES,
    ONLY_OPEN,
    VIEW,
    REFRESH,
    CLEAR,
    TREE,
    LIST,
    COLLAPSE,
    EXPAND,
    CLEAR_HISTORY,
    FOCUS_LIST,
    NEXT,
    PREVIOUS,
    ON_TYPE,
];

/// Commands that need a row or a field with the keyboard.
const HIDDEN: &[&str] = &[
    FROM_VIEW,
    NEXT_INPUT,
    PREVIOUS_INPUT,
    FROM_RESULTS,
    OPEN,
    OPEN_SIDE,
    CURSORS,
    CLOSE_REPLACE,
    CASE,
    WORD,
    REGEX,
    PRESERVE,
    DETAILS,
    REMOVE,
    REPLACE,
    REPLACE_FILE,
    REPLACE_FOLDER,
    COPY,
    COPY_PATH,
    COPY_ALL,
    RESTRICT,
    EXCLUDE,
    INCLUDE_TYPE,
    EXCLUDE_TYPE,
    EXPAND_ALL,
    EDITOR,
    REVEAL,
    ANYWHERE,
];

pub(in crate::workbench) fn handles(id: &str) -> bool {
    SHOWN.contains(&id) || hidden(id)
}

pub(in crate::workbench) fn hidden(id: &str) -> bool {
    HIDDEN.contains(&id)
}

const FIELDS: &str = "SearchSidebar > Input";
const RESULTS: &str = "SearchResults";

/// Keys that work only in one part of the view.
pub(crate) fn keys(
    os: gpui::OperatingSystem,
) -> impl Iterator<Item = (&'static str, &'static str, &'static str)> {
    use gpui::OperatingSystem::{Mac, Windows};
    let mac = os == Mac;
    let pick = move |mac_key, other| if mac { mac_key } else { other };
    let path = match os {
        Mac => "cmd-alt-c",
        Windows => "shift-alt-c",
        _ => "ctrl-alt-c",
    };
    let both = [
        (CASE, pick("cmd-alt-c", "alt-c")),
        (WORD, pick("cmd-alt-w", "alt-w")),
        (REGEX, pick("cmd-alt-r", "alt-r")),
        (PRESERVE, pick("cmd-alt-p", "alt-p")),
        (DETAILS, "cmd-shift-j"),
        (replacement::REVIEW, "cmd-alt-enter"),
    ];
    let fields = [(NEXT_INPUT, "cmd-down"), (PREVIOUS_INPUT, "cmd-up")];
    let results = [
        (REMOVE, pick("cmd-backspace", "delete")),
        (REPLACE, "cmd-shift-1"),
        (REPLACE, "cmd-shift-enter"),
        (COPY, "cmd-c"),
        (COPY_PATH, path),
        (FROM_RESULTS, "cmd-up"),
        (CURSORS, "cmd-shift-l"),
        (RESTRICT, "shift-alt-f"),
        (search_editor::HANDOFF, pick("cmd-enter", "alt-enter")),
    ];
    let in_both = both.into_iter().flat_map(move |(id, key)| {
        // The rows need this key for their path.
        let taken = mac && id == CASE;
        let rows = (!taken).then_some((id, key, RESULTS));
        [Some((id, key, FIELDS)), rows].into_iter().flatten()
    });
    let fields = fields.into_iter().map(|(id, key)| (id, key, FIELDS));
    let results = results.into_iter().map(|(id, key)| (id, key, RESULTS));
    in_both.chain(fields).chain(results)
}

/// `a.test.ts` stands for all files that end in `.test.ts`.
fn type_pattern(name: &str) -> String {
    let escape = workspace::escape_glob;
    match name.split_once('.') {
        Some((_, rest)) => format!("*.{}", escape(rest)),
        None => escape(name),
    }
}

fn with_pattern(field: &str, pattern: &str) -> String {
    let mut patterns: Vec<_> = search::split_patterns(field).collect();
    if !patterns.contains(&pattern) {
        patterns.push(pattern);
    }
    patterns.join(", ")
}

const LINE_END: &str = if cfg!(windows) { "\r\n" } else { "\n" };

/// The first line of a match shows its line and column, the others only
/// their line, all in one column.
fn copied_match(hit: &Match, lines: &[String], indent: usize) -> String {
    let prefix = |ix: usize| match ix {
        0 => format!("{},{}", hit.start.line + 1, hit.start.character + 1),
        _ => (hit.start.line + 1 + ix).to_string(),
    };
    let width = (0..lines.len()).map(|ix| prefix(ix).len()).max();
    let width = width.unwrap_or_default();
    let line = |(ix, line): (usize, &String)| {
        let prefix = prefix(ix);
        let gap = " ".repeat(width - prefix.len());
        format!("{:indent$}{prefix}: {gap}{line}", "")
    };
    let lines: Vec<_> = lines.iter().enumerate().map(line).collect();
    lines.join(LINE_END)
}

fn copied_files(hits: &[Match], lines: &[Vec<String>]) -> String {
    let mut lines = lines.iter();
    let file = |group: &[Match]| {
        let mut text = crate::remote::label(&group[0].path);
        for (hit, lines) in group.iter().zip(&mut lines) {
            text += LINE_END;
            text += &copied_match(hit, lines, 2);
        }
        text
    };
    let files: Vec<_> = hits.chunk_by(|a, b| a.path == b.path).map(file).collect();
    files.join(&LINE_END.repeat(2))
}

impl Workbench {
    /// Whether the command palette offers a command now.
    pub(in crate::workbench) fn search_available(&self, id: &str) -> bool {
        let found = !self.search.matches.is_empty();
        match id {
            TREE => found && !self.search_as_tree(),
            LIST => found && self.search_as_tree(),
            COLLAPSE => found && self.found.results.any_open(),
            EXPAND | FOCUS_LIST | CLEAR => found,
            NEXT | PREVIOUS => found || matches!(self.tabs.get(self.active), Some(Tab::Search(_))),
            CLEAR_HISTORY => !self.found.history.is_empty(),
            _ => !hidden(id),
        }
    }

    /// Names of the state of this view for the conditions of shortcuts.
    pub(in crate::workbench) fn search_context(
        &self,
        w: &Window,
        cx: &App,
    ) -> Vec<(&'static str, bool)> {
        let search = &self.search;
        let shown = self.side_visible(Sidebar::Search);
        let in_list = self.found.focus.is_focused(w);
        let focused = |input: &Entity<InputState>| input.focus_handle(cx).is_focused(w);
        let row = self.row_at_cursor().filter(|_| in_list);
        let first = in_list && self.found.results.at(&search.matches) == Some(0);
        let kind = |test: fn(&Item) -> bool| row.is_some_and(|row| test(&row.item));
        let folder = kind(|item| matches!(item, Item::Folder { .. }));
        let (file, hit) = (
            kind(|item| *item == Item::File),
            kind(|item| *item == Item::Hit),
        );
        vec![
            ("searchViewletVisible", shown),
            ("searchViewletFocus", in_list || search.focused(w, cx)),
            ("hasSearchResult", !search.matches.is_empty()),
            ("replaceActive", search.replacing),
            ("replaceInputBoxFocus", focused(&search.replacement)),
            ("patternIncludesInputBoxFocus", focused(&search.include)),
            ("patternExcludesInputBoxFocus", focused(&search.exclude)),
            ("firstMatchFocus", first),
            ("folderMatchFocus", folder),
            ("fileMatchFocus", file),
            ("matchFocus", hit),
            ("fileMatchOrMatchFocus", row.is_some()),
            ("fileMatchOrFolderMatchFocus", file || folder),
            ("isInSearchTreeView", self.search_as_tree()),
        ]
    }

    fn row_at_cursor(&self) -> Option<&Row> {
        let row = self.found.results.at(&self.search.matches)?;
        Some(&self.found.results.rows()[row])
    }

    fn open_fields(&self) -> Vec<&Entity<InputState>> {
        let search = &self.search;
        let mut fields = vec![&search.query];
        if search.replacing {
            fields.push(&search.replacement);
        }
        if search.filters {
            fields.extend([&search.include, &search.exclude]);
        }
        fields
    }

    fn focus_field(field: &Entity<InputState>, w: &mut Window, cx: &mut Context<Self>) {
        field.update(cx, |input, cx| input.select_all(w, cx));
        w.focus(&field.focus_handle(cx), cx);
    }

    /// What is selected, or the word at the cursor.
    pub(in crate::workbench) fn selected_term(&self, word: bool, cx: &App) -> Option<String> {
        let state = self.tabs.get(self.active)?.editor()?.read(cx);
        let mut range = state.selected_range();
        let nearest = "search.seedWithNearestWord";
        let text = state.value();
        if range.is_empty() && word && self.settings.get(nearest, "") == true {
            range = multi_cursor::word(&text, range.start);
        }
        let term = text.get(range)?;
        (1..=4_096).contains(&term.len()).then(|| term.to_owned())
    }

    fn seed_search(&mut self, word: bool, w: &mut Window, cx: &mut Context<Self>) -> bool {
        let term = self.selected_term(word, cx);
        #[cfg(target_os = "macos")]
        let term = term.or_else(|| self.shared_term(cx));
        let Some(term) = term else {
            return false;
        };
        let search = &mut self.search;
        let term = if search.regex {
            search.escaped = false;
            let term = regex::escape(&term);
            term.replace('\n', r"\n").replace('\t', r"\t")
        } else {
            search.escaped = term.contains(['\n', '\t']);
            match search.escaped {
                true => display_query(&term),
                false => term,
            }
        };
        if search.query.read(cx).value() != term.as_str() {
            (search.query.clone()).update(cx, |input, cx| input.set_value(term, w, cx));
            if self.search_on_type() {
                self.run_search(cx);
            }
        }
        true
    }

    /// Other apps leave the text of their last search here.
    #[cfg(target_os = "macos")]
    fn shared_term(&self, cx: &App) -> Option<String> {
        if self.settings.get("search.globalFindClipboard", "") != true {
            return None;
        }
        let text = cx.read_from_find_pasteboard()?.text()?;
        (1..=4_096).contains(&text.len()).then_some(text)
    }

    /// New searches can start in a Search Editor instead of this view.
    fn search_in_editor(
        &mut self,
        include: Option<&str>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let reuse = match self.settings.get("search.mode", "").as_str() {
            Some("reuseEditor") => true,
            Some("newEditor") => false,
            _ => return false,
        };
        let term = self.selected_term(true, cx);
        let open = self.recent_search_editor().filter(|_| reuse);
        let Some(ix) = open else {
            let folders = json!({ "filesToInclude": include });
            self.open_search_with(search_editor::NEW, &folders, w, cx);
            return true;
        };
        self.activate(ix, w, cx);
        if let Some(Tab::Search(page)) = self.tabs.get_mut(ix) {
            let search = &mut page.search;
            if let Some(term) = term {
                search.escaped = term.contains(['\n', '\t']);
                let term = match search.escaped {
                    true => display_query(&term),
                    false => term,
                };
                (search.query.clone()).update(cx, |input, cx| input.set_value(term, w, cx));
            }
            if let Some(include) = include {
                search.filters |= !include.is_empty();
                let include = include.to_owned();
                (search.include.clone()).update(cx, |input, cx| input.set_value(include, w, cx));
            }
            let id = search.id();
            self.search_editor_command(search_editor::FOCUS, w, cx);
            self.search_editor_changed(id, false, w, cx);
        }
        true
    }

    /// Search only in the folders that were chosen in Explorer.
    pub(in crate::workbench) fn search_from_explorer(
        &mut self,
        folders: String,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.search_in_editor(Some(&folders), w, cx) {
            return;
        }
        self.set_field(true, folders, w, cx);
        self.show_search(false, w, cx);
        self.run_search(cx);
    }

    /// Show the matches of a text that was typed somewhere else.
    pub(in crate::workbench) fn search_in_view(
        &mut self,
        term: String,
        path: Option<PathBuf>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let search = &mut self.search;
        (search.regex, search.case, search.word) = (false, false, false);
        (search.escaped, search.only_open) = (false, false);
        (search.query.clone()).update(cx, |query, cx| query.set_value(term, w, cx));
        self.set_field(true, String::new(), w, cx);
        self.set_field(false, String::new(), w, cx);
        self.show_search(false, w, cx);
        self.found.wanted = path;
        self.run_search(cx);
    }

    fn show_search(&mut self, seeded: bool, w: &mut Window, cx: &mut Context<Self>) {
        self.show_side(Sidebar::Search, w, cx);
        let field = match self.search.replacing && seeded {
            true => self.search.replacement.clone(),
            false => self.search.query.clone(),
        };
        Self::focus_field(&field, w, cx);
    }

    fn move_between_fields(&mut self, back: bool, w: &mut Window, cx: &mut Context<Self>) {
        let fields = self.open_fields();
        let focused = |field: &&Entity<InputState>| field.focus_handle(cx).is_focused(w);
        let Some(at) = fields.iter().position(focused) else {
            return;
        };
        let next = if back {
            at.checked_sub(1)
        } else {
            Some(at + 1)
        };
        match next.map(|at| fields.get(at)) {
            Some(Some(field)) => {
                let field = (*field).clone();
                Self::focus_field(&field, w, cx);
            }
            Some(None) => self.focus_results(w, cx),
            None => {}
        }
    }

    fn set_field(&mut self, include: bool, value: String, w: &mut Window, cx: &mut Context<Self>) {
        let search = &mut self.search;
        search.filters |= !value.is_empty();
        let field = match include {
            true => &search.include,
            false => &search.exclude,
        };
        (field.clone()).update(cx, |input, cx| input.set_value(value, w, cx));
    }

    /// Folders that the chosen rows stand for, as patterns.
    fn folder_patterns(&self) -> Vec<String> {
        let matches = &self.search.matches;
        let mut patterns = vec![];
        for row in self.found.results.targets(matches) {
            let folder = match &row.item {
                Item::Folder { path, .. } => Some(path.as_path()),
                _ => matches[row.hits.start].path.parent(),
            };
            let Some(folder) = folder.filter(|folder| !folder.as_os_str().is_empty()) else {
                continue;
            };
            let pattern = self.workspace.project.search_pattern(folder);
            if !patterns.contains(&pattern) {
                patterns.push(pattern);
            }
        }
        patterns
    }

    fn search_in_folders(&mut self, include: bool, w: &mut Window, cx: &mut Context<Self>) {
        let patterns = self.folder_patterns();
        if patterns.is_empty() {
            return;
        }
        // The only root of the workspace stands for no pattern at all.
        let everything = patterns.iter().any(String::is_empty);
        if everything && !include {
            return;
        }
        let value = if everything {
            String::new()
        } else {
            patterns.join(", ")
        };
        self.set_field(include, value, w, cx);
        Self::focus_field(&self.search.query.clone(), w, cx);
        self.run_search(cx);
    }

    fn search_file_types(&mut self, include: bool, w: &mut Window, cx: &mut Context<Self>) {
        let matches = &self.search.matches;
        let field = match include {
            true => &self.search.include,
            false => &self.search.exclude,
        };
        let mut value = field.read(cx).value().to_string();
        for row in self.found.results.targets(matches) {
            if !matches!(row.item, Item::Folder { .. }) {
                let path = &matches[row.hits.start].path;
                value = with_pattern(&value, &type_pattern(&name(path)));
            }
        }
        self.set_field(include, value, w, cx);
        self.run_search(cx);
    }

    fn copy_results(&mut self, everything: bool, cx: &mut Context<Self>) {
        let matches = &self.search.matches;
        let rows = self.found.results.targets(matches);
        let alone = !everything && rows.iter().all(|row| row.item == Item::Hit);
        let ranges: Vec<Range<usize>> = match everything {
            true => std::iter::once(0..matches.len()).collect(),
            false => rows.iter().map(|row| row.hits.clone()).collect(),
        };
        let hits: Vec<_> = (ranges.into_iter())
            .flat_map(|range| matches[range].iter().cloned())
            .collect();
        if hits.is_empty() {
            return;
        }
        let text = self.results_text(hits, alone, cx);
        cx.spawn(async move |this, cx| {
            let text = text.await;
            let _ = this.update(cx, |app, cx| app.copy_text(text, cx));
        })
        .detach();
    }

    /// What an extension gets when it asks for the results, if the view is
    /// open. After them come those of an AI, which are never there.
    pub(in crate::workbench) fn give_results(&mut self, request_id: u64, cx: &mut Context<Self>) {
        if !self.side_visible(Sidebar::Search) {
            return self.reply(request_id, true, Value::Null);
        }
        let text = self.results_text(self.search.matches.clone(), false, cx);
        cx.spawn(async move |this, cx| {
            let text = text.await + &LINE_END.repeat(2);
            let _ = this.update(cx, |app, _| app.reply(request_id, true, json!(text)));
        })
        .detach();
    }

    fn results_text(
        &mut self,
        hits: Vec<Match>,
        alone: bool,
        cx: &mut Context<Self>,
    ) -> Task<String> {
        let buffers = self.search_buffers(false, cx);
        let settings = self.settings.clone();
        cx.background_spawn(async move {
            let encoding = |path: &Path| settings.default_encoding(Some(path)).encoding;
            let lines = search::full_lines(&hits, &buffers, encoding);
            if !alone {
                return copied_files(&hits, &lines);
            }
            let hits = hits.iter().zip(&lines);
            let copied: Vec<_> = hits
                .map(|(hit, lines)| copied_match(hit, lines, 0))
                .collect();
            copied.join(LINE_END)
        })
    }

    fn copy_result_paths(&mut self, cx: &mut Context<Self>) {
        let matches = &self.search.matches;
        let mut paths: Vec<String> = vec![];
        for row in self.found.results.targets(matches) {
            let path = row.path(matches).map(crate::remote::label);
            if let Some(path) = path.filter(|path| !path.is_empty())
                && !paths.contains(&path)
            {
                paths.push(path);
            }
        }
        if !paths.is_empty() {
            self.copy_text(paths.join(LINE_END), cx);
        }
    }

    /// Put a cursor on each match in the file of this row.
    fn select_results(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(first) = self.row_at_cursor().map(|row| row.hits.start) else {
            return;
        };
        let matches = &self.search.matches;
        let path = matches[first].path.clone();
        let hits: Vec<_> = (matches.iter().filter(|hit| hit.path == path))
            .cloned()
            .collect();
        let placement = host::Placement {
            preview: Some(false),
            ..Default::default()
        };
        self.select_hits(hits, placement, w, cx);
    }

    fn select_hits(
        &mut self,
        hits: Vec<Match>,
        placement: host::Placement,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let path = hits[0].path.clone();
        if hits[0].cell.is_some() || self.is_notebook_file(&path).is_some() {
            // An editor has the text of one cell only.
            return self.show_match(hits[0].clone(), placement, w, cx);
        }
        if self.is_away(&path) {
            self.loads_for(&path, &placement, w, cx, |app, placement, w, cx| {
                app.select_hits(hits, placement, w, cx);
            });
            return;
        }
        let Some(tab) = self.open_file_as(&path, None, false, placement, w, cx) else {
            return;
        };
        let doc = self.tabs.get(tab).and_then(Tab::doc);
        let Some(doc) = doc.filter(|doc| hits[0].matches_text(&doc.text)) else {
            return self.search_edited(&path, cx);
        };
        doc.editor.clone().update(cx, |state, cx| {
            let text = state.text();
            let ranges = hits
                .iter()
                .map(|hit| hit.start.byte(text)..hit.end.byte(text));
            state.set_selections(ranges.map(|range| (range, false)).collect(), cx);
        });
        self.focus_editor(w, cx);
    }

    fn clear_search(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.remember_search(cx);
        self.search.escaped = false;
        for input in [&self.search.query, &self.search.replacement] {
            (input.clone()).update(cx, |input, cx| input.set_value("", w, cx));
        }
        self.run_search(cx);
        self.focus_field_of_view(w, cx);
    }

    pub(in crate::workbench) fn refresh_results(&mut self, cx: &mut Context<Self>) {
        self.found.restore_dismissed();
        self.run_search(cx);
    }

    pub(in crate::workbench) fn search_memory(&self) -> Memory {
        Memory {
            history: self.found.history.clone(),
            tree: self.found.tree,
            editor: self.found.prior.clone(),
            cells: Some(self.found.cells).filter(|filters| *filters != Filters::default()),
        }
    }

    pub(in crate::workbench) fn recall_search(&mut self, memory: Memory) {
        self.found.history = memory.history.checked();
        self.found.tree = memory.tree;
        self.found.cells = memory.cells.unwrap_or_default();
        self.found.prior = memory.editor.and_then(search_editor::Prior::checked);
    }

    /// The filters for notebooks are only there with an open one.
    pub(in crate::workbench) fn filters_cells(&self) -> bool {
        self.tabs.iter().any(|tab| matches!(tab, Tab::Notebook(_)))
    }

    pub(in crate::workbench) fn cell_filters_menu(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let filters = Filters::NAMES.into_iter().zip(self.found.cells.all());
        let menu = filters.enumerate();
        let menu = menu.fold(NativeMenu::new(), |menu, (index, (name, on))| {
            let menu = if index == 2 { menu.separator() } else { menu };
            menu.menu_with_check(name, on, Box::new(FilterCells(index)))
        });
        self.open_menu("search-cell-filters", menu, w, cx);
    }

    pub(in crate::workbench) fn filter_cells(
        &mut self,
        filter: &FilterCells,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.found.cells.toggle(filter.0);
        self.run_search(cx);
    }

    fn focus_field_of_view(&self, w: &mut Window, cx: &mut Context<Self>) {
        if self.side_visible(Sidebar::Search) {
            w.focus(&self.search.query.focus_handle(cx), cx);
        }
    }

    pub(in crate::workbench) fn search_command(
        &mut self,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match id {
            FIND if self.search_in_editor(None, w, cx) => {}
            FIND => {
                let seeded = self.seed_search(true, w, cx);
                self.show_search(seeded, w, cx);
            }
            REPLACING => {
                if !self.search.replacing {
                    self.search.replacing = true;
                    self.run_search(cx);
                }
                let seeded = self.seed_search(false, w, cx);
                self.show_search(seeded, w, cx);
            }
            VIEW => {
                let seed = self.settings.get("search.seedOnFocus", "") == true;
                if seed {
                    self.seed_search(true, w, cx);
                }
                self.show_search(false, w, cx);
            }
            ANYWHERE => {
                self.set_field(true, String::new(), w, cx);
                self.show_search(false, w, cx);
                self.run_search(cx);
            }
            EXCLUDES | ONLY_OPEN => {
                self.search.filters = true;
                match id {
                    EXCLUDES => self.search.ignore_excludes ^= true,
                    _ => self.search.only_open ^= true,
                }
                self.run_search(cx);
                if !self.side_visible(Sidebar::Search) {
                    self.show_side(Sidebar::Search, w, cx);
                }
            }
            REFRESH => {
                self.refresh_results(cx);
            }
            CLEAR => self.clear_search(w, cx),
            TREE | LIST => {
                self.found.tree = Some(id == TREE);
                self.arrange_search();
            }
            COLLAPSE => self.found.results.collapse(&self.search.matches),
            EXPAND => {
                let all = 0..self.search.matches.len();
                self.found.results.expand(all, &self.search.matches);
            }
            EXPAND_ALL => {
                if let Some(hits) = self.row_at_cursor().map(|row| row.hits.clone()) {
                    self.found.results.expand(hits, &self.search.matches);
                }
            }
            CLEAR_HISTORY => self.found.history = Default::default(),
            FOCUS_LIST => {
                self.show_side(Sidebar::Search, w, cx);
                self.focus_results(w, cx);
            }
            NEXT | PREVIOUS => {
                if !self.step_search_editor(id == PREVIOUS, w, cx) {
                    self.step_result(id == PREVIOUS, w, cx);
                }
            }
            ON_TYPE => {
                let key = "search.searchOnType";
                let on = self.settings.get(key, "") != false;
                if let Err(error) = self.write_preference(false, key, json!(!on), cx) {
                    self.message("error", error.to_string(), cx);
                }
            }
            FROM_VIEW => {
                let lines = self.context_lines().unwrap_or(0);
                self.open_search_editor(self.search.settings(cx), lines, w, cx);
            }
            NEXT_INPUT | PREVIOUS_INPUT => self.move_between_fields(id == PREVIOUS_INPUT, w, cx),
            FROM_RESULTS => {
                let field = self.open_fields().last().map(|field| (*field).clone());
                if let Some(field) = field {
                    Self::focus_field(&field, w, cx);
                }
            }
            OPEN | OPEN_SIDE => self.open_result(id == OPEN_SIDE, w, cx),
            CURSORS => self.select_results(w, cx),
            CLOSE_REPLACE => {
                self.search.replacing = false;
                self.run_search(cx);
                self.focus_field_of_view(w, cx);
            }
            CASE | WORD | REGEX | PRESERVE => {
                match id {
                    CASE => self.search.case ^= true,
                    WORD => self.search.word ^= true,
                    REGEX => self.search.regex ^= true,
                    _ => self.search.preserve_case ^= true,
                }
                self.run_search(cx);
            }
            DETAILS => {
                self.search.filters ^= true;
                let field = match self.search.filters {
                    true => self.search.include.clone(),
                    false => self.search.query.clone(),
                };
                Self::focus_field(&field, w, cx);
            }
            REMOVE => self.dismiss_results(cx),
            REPLACE | REPLACE_FILE | REPLACE_FOLDER => self.replace_results(w, cx),
            COPY => self.copy_results(false, cx),
            COPY_ALL => self.copy_results(true, cx),
            COPY_PATH => self.copy_result_paths(cx),
            RESTRICT | EXCLUDE => self.search_in_folders(id == RESTRICT, w, cx),
            INCLUDE_TYPE | EXCLUDE_TYPE => self.search_file_types(id == INCLUDE_TYPE, w, cx),
            EDITOR => self.focus_editor(w, cx),
            REVEAL => {
                let matches = &self.search.matches;
                let path = self.row_at_cursor().and_then(|row| row.path(matches));
                if let Some(path) = path.map(Path::to_owned) {
                    self.show_side(Sidebar::Explorer, w, cx);
                    self.expanded = true;
                    self.show_in_tree(&path, true);
                }
            }
            _ => {}
        }
        cx.notify();
    }

    pub(in crate::workbench) fn search_menu(
        &mut self,
        row: usize,
        position: gpui::Point<gpui::Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.point_at_row(row);
        w.focus(&self.found.focus, cx);
        cx.notify();
        let Some(row) = self.row_at_cursor() else {
            return;
        };
        let menu = RowMenu::new("SearchContext").with(self.result_facts(row));
        let menu = self.menu_of(menu, None, w, cx);
        menu_key::show("search", menu, position, w, cx);
    }

    /// What the menu and the buttons of a row ask for.
    pub(in crate::workbench) fn result_facts(&self, row: &Row) -> [Fact; 9] {
        let path = row.path(&self.search.matches);
        let inside = path.is_some_and(|path| self.workspace.project.folder(path).is_some());
        let folder = matches!(row.item, Item::Folder { .. });
        let file = row.item == Item::File;
        [
            ("matchFocus", flag(row.item == Item::Hit)),
            ("fileMatchFocus", flag(file)),
            ("folderMatchFocus", flag(folder)),
            // In spite of its name, this is about every row.
            ("fileMatchOrMatchFocus", flag(true)),
            ("folderMatchWithResourceFocus", flag(folder && inside)),
            (
                "fileMatchOrFolderMatchWithResourceFocus",
                flag(file || (folder && inside)),
            ),
            ("isEditableItem", flag(true)),
            ("replaceActive", flag(self.search.replacing)),
            ("hasSearchResult", flag(true)),
        ]
    }

    /// Open the match of a row from its button.
    pub(in crate::workbench) fn run_on_row(
        &mut self,
        row: usize,
        id: &'static str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.point_at_row(row);
        w.focus(&self.found.focus, cx);
        self.search_command(id, w, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn every_command_has_a_row_and_only_one_place() {
        let mut all: Vec<_> = SHOWN.iter().chain(HIDDEN).collect();
        for id in &all {
            assert!(COMMANDS.iter().any(|row| row.0 == **id), "{id}");
        }
        let count = all.len();
        all.sort();
        all.dedup();
        assert_eq!(all.len(), count);
        use gpui::OperatingSystem::{Linux, Mac, Windows};
        for os in [Mac, Windows, Linux] {
            let keys: Vec<_> = keys(os).collect();
            for (ix, (id, key, context)) in keys.iter().enumerate() {
                assert!(handles(id) || *id == replacement::REVIEW || *id == search_editor::HANDOFF);
                assert!(gpui::Keystroke::parse(key).is_ok());
                let other = keys[..ix]
                    .iter()
                    .find(|other| other.1 == *key && other.2 == *context);
                assert!(
                    other.is_none_or(|other| other.0 == *id),
                    "{key} in {context}"
                );
            }
        }
    }

    #[test]
    fn file_types_become_patterns_once() {
        assert_eq!(type_pattern("a.test.ts"), "*.test.ts");
        assert_eq!(type_pattern("Makefile"), "Makefile");
        assert_eq!(type_pattern(".gitignore"), "*.gitignore");
        assert_eq!(type_pattern("[id].tsx"), "*.tsx");
        assert_eq!(with_pattern("", "*.ts"), "*.ts");
        assert_eq!(with_pattern("src, *.ts", "*.ts"), "src, *.ts");
        assert_eq!(with_pattern("*.{a,b}", "*.ts"), "*.{a,b}, *.ts");
    }

    #[test]
    fn copied_matches_line_up() {
        let dir = tempfile::tempdir().unwrap();
        let text = "\n".repeat(8) + "  one x\ntwo x\n";
        fs::write(dir.path().join("a"), text).unwrap();
        fs::write(dir.path().join("b"), "x").unwrap();
        let query = Query {
            term: r"x\ntwo|x".into(),
            regex: true,
            ..Default::default()
        };
        let found = search::find(dir.path(), &query, &Buffers::new(), || false);
        let hits = found.unwrap().hits;
        let lines = search::full_lines(&hits, &Buffers::new(), |_| document::Encoding::Utf8);
        let text = copied_match(&hits[0], &lines[0], 0);
        assert_eq!(text, format!("9,7:   one x{LINE_END}10:  two x"));
        let text = copied_files(&hits, &lines);
        let parts: Vec<_> = text.split(&LINE_END.repeat(2)).collect();
        assert_eq!(parts.len(), 2);
        assert_eq!(parts[0].lines().count(), 4);
        assert_eq!(parts[0].lines().nth(3), Some("  10,5: two x"));
        let expected = format!("{}{LINE_END}  1,1: x", hits[2].path.display());
        assert_eq!(parts[1], expected);
    }
}
