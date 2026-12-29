//! The Problems panel projects the latest host snapshot. Only the current
//! projection can handle an open, copy or Quick Fix action.
mod actions;
pub(super) mod columns;
mod copy;
pub(super) mod filter;
#[cfg(test)]
mod filter_cases;
mod marks;
pub(super) mod table;
mod tree;
mod walk;
use super::*;
use crate::workbench::locale::Hint;
use crate::workbench::search::list::Opening;
use gpui::App;
use host::Problem;
pub(super) use marks::{Mark, marks};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use table::{Column, Sort};
pub(super) use tree::Row;
pub(super) use walk::at as problem_at;

/// Shows the view, or closes it while it has the keyboard.
pub(super) const VIEW: &str = "problems";
pub(super) const FOCUS: &str = "workbench.action.problems.focus";
pub(super) const TOGGLE: &str = "workbench.actions.view.toggleProblems";
pub(super) const FILTER: &str = "problems.action.focusFilter";
pub(super) const FROM_FILTER: &str = "problems.action.focusProblemsFromFilter";
pub(super) const RESET: &str = "problems.action.clearFilters";
pub(super) const ERRORS: &str = "workbench.actions.workbench.panel.markers.view.toggleErrors";
pub(super) const WARNINGS: &str = "workbench.actions.workbench.panel.markers.view.toggleWarnings";
pub(super) const INFO: &str = "workbench.actions.workbench.panel.markers.view.toggleInfos";
pub(super) const ACTIVE: &str = "workbench.actions.workbench.panel.markers.view.toggleActiveFile";
pub(super) const EXCLUDED: &str =
    "workbench.actions.workbench.panel.markers.view.toggleExcludedFiles";
pub(super) const TREE: &str = "workbench.actions.table.workbench.panel.markers.view.viewAsTree";
pub(super) const TABLE: &str = "workbench.actions.table.workbench.panel.markers.view.viewAsTable";
pub(super) const COLLAPSE: &str =
    "workbench.actions.treeView.workbench.panel.markers.view.collapseAll";
pub(super) const EXPAND: &str = "workbench.actions.treeView.workbench.panel.markers.view.expandAll";
pub(super) const ALL_LINES: &str = "problems.action.showMultilineMessage";
pub(super) const ONE_LINE: &str = "problems.action.showSinglelineMessage";
pub(super) const NEXT: &str = "editor.action.marker.nextInFiles";
pub(super) const PREVIOUS: &str = "editor.action.marker.prevInFiles";
pub(super) const NEXT_HERE: &str = "editor.action.marker.next";
pub(super) const PREVIOUS_HERE: &str = "editor.action.marker.prev";
pub(super) const FIX: &str = "problems.action.showQuickFixes";
pub(super) const CLEAR: &str = "problems.action.clearFilterText";
pub(super) const OPEN: &str = "problems.action.open";
pub(super) const SIDE: &str = "problems.action.openToSide";
pub(super) const COPY: &str = "problems.action.copy";
pub(super) const COPY_MESSAGE: &str = "problems.action.copyMessage";
pub(super) const COPY_RELATED: &str = "problems.action.copyRelatedInformationMessage";

/// Commands for the palette.
const SHOWN: [&str; 20] = [
    VIEW,
    FOCUS,
    FILTER,
    RESET,
    ERRORS,
    WARNINGS,
    INFO,
    ACTIVE,
    EXCLUDED,
    TREE,
    TABLE,
    COLLAPSE,
    EXPAND,
    ALL_LINES,
    ONE_LINE,
    NEXT,
    PREVIOUS,
    NEXT_HERE,
    PREVIOUS_HERE,
    FIX,
];

/// Commands for keys, menus and extensions.
const HIDDEN: [&str; 8] = [
    TOGGLE,
    FROM_FILTER,
    CLEAR,
    OPEN,
    SIDE,
    COPY,
    COPY_MESSAGE,
    COPY_RELATED,
];

pub(super) fn handles(id: &str) -> bool {
    SHOWN.contains(&id) || HIDDEN.contains(&id)
}

/// How the view looks, remembered for each folder and window.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct Memory {
    filter: filter::Filter,
    /// Only what the user chose here. Otherwise the setting counts.
    table: Option<bool>,
    sort: Option<Sort>,
    single_line: bool,
    widths: columns::Widths,
}

impl Memory {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// The problem that F8 went to.
struct Walked {
    id: u64,
    editor: Entity<EditorState>,
}

pub(super) struct Panel {
    pub query: Entity<InputState>,
    pub focus: FocusHandle,
    pub scroll: UniformListScrollHandle,
    pub filter: filter::Filter,
    pub rows: filter::Rows,
    pub generation: u64,
    /// The files that have problems, and their folders.
    pub marks: HashMap<PathBuf, Mark>,
    pub tree: tree::Tree,
    pub sort: Option<Sort>,
    pub widths: columns::Widths,
    /// The view that the user chose, whatever the setting says.
    table: Option<bool>,
    /// The file that the user looks at, and whether it has problems.
    path: Option<PathBuf>,
    known: bool,
    opening: Option<gpui::Task<()>>,
    walked: Option<Walked>,
    #[cfg(feature = "smoke")]
    pub bounds: Vec<gpui::Bounds<gpui::Pixels>>,
}

impl Panel {
    /// Whether the editor shows a problem that a command went to.
    pub fn is_walking(&self) -> bool {
        self.walked.is_some()
    }

    pub fn new(w: &mut Window, cx: &mut Context<Workbench>) -> Self {
        let query = cx.new(|cx| {
            InputState::new(w, cx).hint(
                "Filter (e.g. text, **/*.ts, !**/node_modules/**, @source:ts)",
                w,
                cx,
            )
        });
        cx.subscribe_here(&query, w, |app, field, event: &InputEvent, _, cx| {
            if matches!(event, InputEvent::Change) {
                let text = field.read(cx).value().to_string();
                app.note_search(page_searches::Field::Problems, text.clone(), cx);
                app.problem_view.filter.text = text;
                app.refresh_problems();
                cx.notify();
            }
        })
        .detach();
        Self {
            query,
            focus: cx.focus_handle().tab_stop(true),
            scroll: UniformListScrollHandle::new(),
            filter: Default::default(),
            rows: Default::default(),
            generation: 0,
            marks: Default::default(),
            tree: Default::default(),
            sort: None,
            widths: Default::default(),
            table: None,
            path: None,
            known: false,
            opening: None,
            walked: None,
            #[cfg(feature = "smoke")]
            bounds: vec![],
        }
    }

    /// How many problems are in the list.
    pub fn count(&self) -> usize {
        self.rows.indices.len()
    }

    /// How many problems the filter leaves, while it leaves some out.
    pub fn filtered(&self) -> Option<String> {
        let (shown, all) = (self.rows.indices.len(), self.rows.total());
        (shown != all).then(|| phrase(&format!("Showing {shown} of {all}")).into_owned())
    }

    // Only explicit navigation should move the viewport. A diagnostic
    // publication can arrive while scrolling away from the selection.
    fn reveal(&self) {
        if let Some(row) = self.tree.selected {
            self.scroll.scroll_to_item(row, ScrollStrategy::Nearest);
        }
    }

    pub fn select(&mut self, row: usize, items: &[Problem]) {
        self.tree.select(row, items);
        self.reveal();
    }

    pub fn toggle(&mut self, row: usize, items: &[Problem]) {
        self.tree.toggle(row, items, &self.rows);
        self.generation += 1;
        self.reveal();
    }

    /// The place of the row with the cursor, if it is not a problem itself.
    fn related<'a>(&self, items: &'a [Problem]) -> Option<&'a host::RelatedPlace> {
        match self.tree.rows.get(self.tree.selected?)? {
            Row::Related { index, place, .. } => items.get(*index)?.related.get(*place),
            _ => None,
        }
    }
}

impl Workbench {
    fn problem_file(&self) -> Option<PathBuf> {
        match self.front_tab()? {
            Tab::Notebook(book) | Tab::Twin(book) => book
                .focused_key()
                .or(book.path.as_deref())
                .map(Path::to_owned),
            Tab::Diff(diff, _) => crate::address::file(&diff.modified),
            tab => self.active_key().or(tab.path()).map(Path::to_owned),
        }
    }

    pub(super) fn problems_visible(&self) -> bool {
        self.tab_open(Bottom::Problems)
    }

    pub(super) fn problems_as_table(&self) -> bool {
        let setting = || self.settings.get("problems.defaultViewMode", "") == "table";
        self.problem_view.table.unwrap_or_else(setting)
    }

    pub(super) fn sync_active_problem_file(&mut self) {
        let path = self.problem_file();
        if self.problem_view.path == path {
            return;
        }
        if self.problem_view.filter.active_only {
            return self.refresh_problems();
        }
        self.problem_view.known = self.has_problems(path.as_deref());
        self.problem_view.path = path;
        self.reveal_problem_file();
    }

    fn has_problems(&self, path: Option<&Path>) -> bool {
        path.is_some_and(|path| self.problems.iter().any(|problem| problem.path == path))
    }

    /// The first row of the file that the user looks at, or the selection if
    /// it is in this file.
    fn problem_file_row(&mut self) -> Option<(usize, bool)> {
        if self.settings.get("problems.autoReveal", "") == false {
            return None;
        }
        let panel = &mut self.problem_view;
        let path = panel.path.clone().filter(|_| !panel.filter.active_only)?;
        let count = panel.tree.rows.len();
        let row = panel.tree.reveal(&path, &self.problems, &panel.rows);
        if panel.tree.rows.len() != count {
            panel.generation += 1;
        }
        row
    }

    fn reveal_problem_file(&mut self) {
        if !self.problems_visible() {
            return;
        }
        let row = self.problem_file_row();
        let scroll = &self.problem_view.scroll;
        match row {
            Some((row, true)) => scroll.scroll_to_item(row, ScrollStrategy::Nearest),
            Some((row, false)) => scroll.scroll_to_item_strict(row, ScrollStrategy::Top),
            None => {}
        }
    }

    pub(super) fn refresh_problems(&mut self) {
        self.outline.problems_changed();
        let active = self.problem_file();
        let known = self.has_problems(active.as_deref());
        let table = self.problems_as_table();
        let project = &self.workspace.project;
        let excludes = &self.workspace.excludes;
        let excluded = |path: &Path| {
            let folder = project.folder(path);
            folder.is_some_and(|folder| excludes.excluded(&folder.path, path))
        };
        let panel = &mut self.problem_view;
        let filter = &panel.filter;
        panel.rows = filter.rows(&self.problems, project, active.as_deref(), excluded, table);
        if let Some(sort) = panel.sort.filter(|_| table) {
            sort.arrange(&mut panel.rows.indices, &self.problems);
        }
        panel.path = active;
        panel.generation += 1;
        panel.tree.table = table;
        panel.tree.rebuild(&self.problems, &panel.rows, false);
        if !std::mem::replace(&mut panel.known, known) && known {
            self.reveal_problem_file();
        }
    }

    pub(super) fn focus_problems(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.problem_view.tree.selected.is_none() {
            let file = self.problem_file_row();
            let panel = &mut self.problem_view;
            let row = file.and_then(|(row, _)| panel.tree.marker_from(row));
            if let Some(row) = row.or_else(|| panel.tree.initial()) {
                panel.select(row, &self.problems);
            }
        }
        w.focus(&self.problem_view.focus, cx);
    }

    fn close_problems(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.lower_tab(Bottom::Problems);
        self.focus_editor(w, cx);
        cx.notify();
    }

    pub(super) fn problem_command(&mut self, cmd: &str, w: &mut Window, cx: &mut Context<Self>) {
        let visible = self.problems_visible();
        match cmd {
            VIEW if visible && self.tab_has_focus(Bottom::Problems, w, cx) => {
                return self.close_problems(w, cx);
            }
            TOGGLE if visible => return self.close_problems(w, cx),
            VIEW | FOCUS | TOGGLE => return self.show_bottom(Bottom::Problems, w, cx),
            NEXT | PREVIOUS | NEXT_HERE | PREVIOUS_HERE => {
                let back = matches!(cmd, PREVIOUS | PREVIOUS_HERE);
                return self.walk_problems(back, matches!(cmd, NEXT | PREVIOUS), w, cx);
            }
            CLEAR | FROM_FILTER | OPEN | SIDE | COPY | COPY_MESSAGE | COPY_RELATED if !visible => {
                return;
            }
            _ if !visible => self.show_bottom(Bottom::Problems, w, cx),
            _ => {}
        }
        let panel = &mut self.problem_view;
        match cmd {
            FILTER => {
                w.focus(&panel.query.focus_handle(cx), cx);
                panel.query.update(cx, |field, cx| {
                    field.set_selected_range(0..field.text().len(), cx)
                });
            }
            FROM_FILTER => self.focus_problems(w, cx),
            ERRORS | WARNINGS | INFO | ACTIVE | EXCLUDED | CLEAR | RESET => {
                match cmd {
                    ERRORS => panel.filter.hidden[0] ^= true,
                    WARNINGS => panel.filter.hidden[1] ^= true,
                    INFO => panel.filter.hidden[2] ^= true,
                    ACTIVE => panel.filter.active_only ^= true,
                    EXCLUDED => panel.filter.skip_excluded ^= true,
                    _ => {
                        if cmd == RESET {
                            panel.filter = Default::default();
                        }
                        panel.filter.text.clear();
                        panel
                            .query
                            .update(cx, |field, cx| field.set_value("", w, cx));
                    }
                }
                self.refresh_problems();
            }
            TREE | TABLE => {
                panel.table = Some(cmd == TABLE);
                self.refresh_problems();
                self.problem_view.reveal();
                w.focus(&self.problem_view.focus, cx);
            }
            ALL_LINES | ONE_LINE => {
                panel.tree.set_single(cmd == ONE_LINE);
                self.refresh_problems();
                self.problem_view.reveal();
            }
            COLLAPSE | EXPAND => {
                let open = cmd == EXPAND;
                (panel.tree).expand_all(open, &self.problems, &panel.rows);
                panel.generation += 1;
                panel.reveal();
                w.focus(&panel.focus, cx);
            }
            FIX => self.fix_problem(w, cx),
            OPEN | SIDE => self.open_problem_row(
                Opening {
                    focus: true,
                    keep: true,
                    side: cmd == SIDE,
                },
                w,
                cx,
            ),
            COPY | COPY_MESSAGE => {
                let markers = panel.tree.markers(&self.problems, &panel.rows);
                let markers = markers.iter().map(|&index| &self.problems[index]);
                let text = match cmd {
                    COPY => copy::details(markers),
                    _ => copy::messages(markers),
                };
                self.copy_text(text, cx);
            }
            COPY_RELATED => {
                let message = panel.related(&self.problems);
                if let Some(message) = message.map(|place| place.message.clone()) {
                    self.copy_text(message, cx);
                }
            }
            _ => return,
        }
        cx.notify();
    }

    /// Choose a problem in the list, and open its file there.
    pub(super) fn show_problem(
        &mut self,
        problem: &Problem,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_bottom(Bottom::Problems, w, cx);
        let (panel, all) = (&mut self.problem_view, &self.problems);
        let closed = panel.tree.rows.iter().position(|row| match *row {
            Row::File {
                first, expanded, ..
            } => !expanded && all[first].path == problem.path,
            _ => false,
        });
        if let Some(row) = closed {
            panel.toggle(row, all);
        }
        let found =
            panel.tree.rows.iter().position(
                |row| matches!(*row, Row::Marker { index, .. } if all[index] == *problem),
            );
        if let Some(row) = found {
            panel.select(row, all);
        }
        cx.notify();
    }

    /// Order the table by a column, or go back to the usual order.
    pub(super) fn sort_problems(&mut self, by: Column, cx: &mut Context<Self>) {
        let panel = &mut self.problem_view;
        panel.sort = Sort::clicked(panel.sort, by);
        self.refresh_problems();
        self.problem_view.reveal();
        cx.notify();
    }

    /// Whether the palette lists a command now.
    pub(super) fn problem_command_listed(&self, id: &str) -> bool {
        match id {
            TREE => self.problems_as_table(),
            TABLE => !self.problems_as_table(),
            COLLAPSE | EXPAND => !self.problems_as_table(),
            ALL_LINES | ONE_LINE => self.problems_visible(),
            _ => !HIDDEN.contains(&id),
        }
    }

    /// Whether the keyboard is in the filter.
    pub(super) fn filters_problems(&self, w: &Window, cx: &App) -> bool {
        let query = self.problem_view.query.focus_handle(cx);
        self.problems_visible() && query.is_focused(w)
    }

    /// Names of the state of this view for the conditions of shortcuts.
    pub(super) fn problem_context(&self, w: &Window, cx: &App) -> Vec<(&'static str, bool)> {
        let panel = &self.problem_view;
        let visible = self.problems_visible();
        let listed = visible && panel.focus.is_focused(w);
        let row = panel.tree.selected.filter(|_| listed);
        let row = row.map(|row| panel.tree.rows[row]);
        let [errors, warnings, infos] = panel.filter.hidden;
        let typing = self.filters_problems(w, cx);
        vec![
            ("problemsVisibility", visible),
            ("problemFocus", matches!(row, Some(Row::Marker { .. }))),
            (
                "relatedInformationFocus",
                matches!(row, Some(Row::Related { .. })),
            ),
            ("problemsFilterFocus", typing),
            ("problems.filter.errors", !errors),
            ("problems.filter.warnings", !warnings),
            ("problems.filter.info", !infos),
            ("problems.filter.activeFile", panel.filter.active_only),
            ("problems.filter.excludedFiles", panel.filter.skip_excluded),
        ]
    }

    pub(super) fn problem_memory(&self) -> Memory {
        let panel = &self.problem_view;
        Memory {
            filter: panel.filter.clone(),
            table: panel.table,
            sort: panel.sort,
            single_line: panel.tree.single(),
            widths: panel.widths,
        }
    }

    pub(super) fn recall_problems(
        &mut self,
        memory: Memory,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let panel = &mut self.problem_view;
        let text = memory.filter.text.clone();
        panel
            .query
            .update(cx, |field, cx| field.set_value(text, w, cx));
        panel.filter = memory.filter;
        panel.table = memory.table;
        panel.sort = memory.sort;
        panel.widths = memory.widths;
        panel.tree.set_single(memory.single_line);
        self.refresh_problems();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_command_has_one_row() {
        for id in SHOWN.into_iter().chain(HIDDEN) {
            let rows = COMMANDS.iter().filter(|entry| entry.0 == id);
            assert_eq!(rows.count(), 1, "{id}");
        }
        assert!(HIDDEN.iter().all(|id| !SHOWN.contains(id)));
    }

    #[test]
    fn a_view_as_it_starts_needs_no_memory() {
        assert!(Memory::default().is_empty());
        let old: Memory = serde_json::from_value(json!({})).unwrap();
        assert!(old.is_empty());
        let memory = Memory {
            table: Some(true),
            sort: Sort::clicked(None, Column::File),
            ..Default::default()
        };
        let text = serde_json::to_string(&memory).unwrap();
        assert!(!memory.is_empty());
        assert_eq!(serde_json::from_str::<Memory>(&text).unwrap(), memory);
    }
}
