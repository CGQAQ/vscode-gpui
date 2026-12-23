//! The Problems panel projects the latest host snapshot. Only the current
//! projection can handle an open, copy or Quick Fix action.
mod filter;
mod tree;
use super::*;
use host::Problem;
pub(super) use tree::Row;

pub(super) const FILTER: &str = "problems.action.focusFilter";
pub(super) const RESET: &str = "problems.action.clearFilters";
pub(super) const ERRORS: &str = "workbench.actions.workbench.panel.markers.view.toggleErrors";
pub(super) const WARNINGS: &str = "workbench.actions.workbench.panel.markers.view.toggleWarnings";
pub(super) const INFO: &str = "workbench.actions.workbench.panel.markers.view.toggleInfos";
pub(super) const ACTIVE: &str = "workbench.actions.workbench.panel.markers.view.toggleActiveFile";
pub(super) const COLLAPSE: &str =
    "workbench.actions.treeView.workbench.panel.markers.view.collapseAll";
pub(super) const EXPAND: &str = "workbench.actions.treeView.workbench.panel.markers.view.expandAll";
pub(super) const NEXT: &str = "editor.action.marker.nextInFiles";
pub(super) const PREVIOUS: &str = "editor.action.marker.prevInFiles";
pub(super) const FIX: &str = "problems.action.showQuickFixes";
const CLEAR: &str = "problems.action.clearFilterText";
pub(super) const OPEN: &str = "problems.action.open";
const SIDE: &str = "problems.action.openToSide";
const COPY: &str = "problems.action.copyMessage";

pub(super) fn handles(id: &str) -> bool {
    matches!(
        id,
        FILTER
            | RESET
            | ERRORS
            | WARNINGS
            | INFO
            | ACTIVE
            | COLLAPSE
            | EXPAND
            | NEXT
            | PREVIOUS
            | FIX
            | CLEAR
            | OPEN
            | SIDE
            | COPY
    )
}

pub(super) struct Panel {
    pub query: Entity<InputState>,
    pub focus: FocusHandle,
    pub scroll: UniformListScrollHandle,
    pub filter: filter::Filter,
    pub rows: filter::Rows,
    pub generation: u64,
    pub tree: tree::Tree,
    path: Option<PathBuf>,
    #[cfg(feature = "smoke")]
    pub bounds: Vec<gpui::Bounds<gpui::Pixels>>,
}

impl Panel {
    pub fn new(w: &mut Window, cx: &mut Context<Workbench>) -> Self {
        let query = cx.new(|cx| {
            InputState::new(w, cx).placeholder("Filter (e.g. text, *.rs, !*.js, @source:rustc)")
        });
        cx.subscribe_in(&query, w, |app, field, event: &InputEvent, _, cx| {
            if matches!(event, InputEvent::Change) {
                app.problem_view.filter.text = field.read(cx).value().to_string();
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
            tree: Default::default(),
            path: None,
            #[cfg(feature = "smoke")]
            bounds: vec![],
        }
    }

    pub fn count_label(&self, total: usize) -> String {
        if self.filter.enabled() {
            format!("{}/{total}", self.rows.indices.len())
        } else {
            total.to_string()
        }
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
        self.tree.toggle(row, items, &self.rows.indices);
        self.generation += 1;
        self.reveal();
    }
}

impl Workbench {
    fn problem_file(&self) -> Option<PathBuf> {
        match self.tabs.get(self.active)? {
            Tab::Notebook(book) => book.path.clone(),
            Tab::Diff(diff, _) => url::Url::parse(&diff.modified).ok()?.to_file_path().ok(),
            tab => tab.path().map(Path::to_owned),
        }
    }

    pub(super) fn sync_active_problem_file(&mut self) {
        if self.problem_view.filter.active_only && self.problem_view.path != self.problem_file() {
            self.refresh_problems();
        }
    }

    pub(super) fn refresh_problems(&mut self) {
        self.outline.problems_changed();
        let active = self.problem_file();
        let panel = &mut self.problem_view;
        panel.path = active;
        panel.rows = panel.filter.rows(
            &self.problems,
            &self.workspace.project,
            panel.path.as_deref(),
        );
        panel.generation += 1;
        panel.tree.rebuild(
            &self.problems,
            &panel.rows.indices,
            self.bottom_visible && self.bottom == Bottom::Problems,
        );
    }

    pub(super) fn focus_problems(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let panel = &mut self.problem_view;
        if panel.tree.selected.is_none()
            && let Some(row) = panel.tree.initial()
        {
            panel.select(row, &self.problems);
        }
        w.focus(&panel.focus, cx);
    }

    pub(super) fn problem_command(&mut self, cmd: &str, w: &mut Window, cx: &mut Context<Self>) {
        if !matches!(cmd, NEXT | PREVIOUS)
            && (!self.bottom_visible || self.bottom != Bottom::Problems)
        {
            self.show_bottom(Bottom::Problems, w, cx);
        }
        let panel = &mut self.problem_view;
        match cmd {
            FILTER => {
                w.focus(&panel.query.focus_handle(cx), cx);
                panel.query.update(cx, |field, cx| {
                    field.set_selected_range(0..field.text().len(), cx)
                });
            }
            ERRORS | WARNINGS | INFO | ACTIVE | CLEAR | RESET => {
                match cmd {
                    ERRORS => panel.filter.hidden[0] ^= true,
                    WARNINGS => panel.filter.hidden[1] ^= true,
                    INFO => panel.filter.hidden[2] ^= true,
                    ACTIVE => panel.filter.active_only ^= true,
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
            COLLAPSE | EXPAND => {
                panel
                    .tree
                    .expand_all(cmd == EXPAND, &self.problems, &panel.rows.indices);
                panel.generation += 1;
                panel.reveal();
                w.focus(&panel.focus, cx);
            }
            NEXT | PREVIOUS | FIX | OPEN | SIDE | COPY => {
                let target = if matches!(cmd, NEXT | PREVIOUS) {
                    panel.tree.next_marker(cmd == PREVIOUS)
                } else {
                    panel.tree.selected
                };
                if let Some(row) = target {
                    let generation = panel.generation;
                    self.open_problem(generation, row, cmd, w, cx);
                } else {
                    let message = if panel.tree.rows.is_empty() {
                        "No matching problems."
                    } else {
                        "Expand a file to navigate its problems."
                    };
                    self.message("info", message, cx);
                }
            }
            _ => return,
        }
        cx.notify();
    }

    pub(super) fn click_problem(
        &mut self,
        generation: u64,
        row: usize,
        event: &gpui::ClickEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let panel = &self.problem_view;
        let opens = match panel.tree.marker(row) {
            Some(_) => self.click_opens(event),
            None => self.click_expands(event),
        };
        if opens {
            return self.open_problem(generation, row, OPEN, w, cx);
        }
        if generation == panel.generation {
            self.problem_view.select(row, &self.problems);
            w.focus(&self.problem_view.focus, cx);
            cx.notify();
        }
    }

    pub(super) fn open_problem(
        &mut self,
        generation: u64,
        row: usize,
        command: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let panel = &mut self.problem_view;
        if generation != panel.generation {
            return;
        }
        let Some(index) = panel.tree.marker(row) else {
            if command == OPEN && matches!(panel.tree.rows.get(row), Some(Row::File { .. })) {
                panel.toggle(row, &self.problems);
                w.focus(&panel.focus, cx);
                cx.notify();
            }
            return;
        };
        panel.select(row, &self.problems);
        let problem = &self.problems[index];
        if command == COPY {
            cx.write_to_clipboard(gpui::ClipboardItem::new_string(problem.message.clone()));
            return;
        }
        let path = problem.path.clone();
        let version = problem.model_version_id;
        let start = Pos {
            line: problem.line,
            character: problem.character,
        };
        let end = Pos {
            line: problem.end_line,
            character: problem.end_character,
        };
        let placement = host::Placement {
            preview: Some(false),
            column: (command == SIDE).then_some(-2),
            ..Default::default()
        };
        let Some(ix) = self.open_file_as(&path, None, false, placement, w, cx) else {
            return;
        };
        let Some(editor) = self.tabs.get(ix).and_then(Tab::editor) else {
            return;
        };
        // A same-length edit can leave a range valid but pointing at unrelated
        // text. A versioned marker belongs to the exact model that produced it.
        if command == FIX
            && let Some(version) = version
            && !self
                .model_index(ix)
                .and_then(|i| self.tabs[i].doc())
                .is_some_and(|doc| {
                    doc.version == version
                        && !doc.editor.read(cx).is_composing()
                        && doc.editor.read(cx).value() == doc.text
                })
        {
            self.message(
                "warn",
                "This problem is out of date. Wait for updated diagnostics.",
                cx,
            );
            return;
        }
        let text = editor.read(cx).text();
        let valid = start <= end
            && [start, end]
                .into_iter()
                .all(|pos| Pos::at(text, pos.byte(text)) == pos);
        if !valid {
            self.message(
                "warn",
                "The reported problem range is no longer available.",
                cx,
            );
            return;
        }
        self.set_selection(ix, start, end, cx);
        if command == FIX && ix == self.active {
            self.code_action(code_actions::FIX, &Value::Null, cx);
        }
    }

    /// Selects a problem in the list, and opens its file there.
    pub(super) fn show_problem(
        &mut self,
        problem: &Problem,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_bottom(Bottom::Problems, w, cx);
        let (panel, all) = (&mut self.problem_view, &self.problems);
        let find = |panel: &Panel, file: bool| {
            panel.tree.rows.iter().position(|row| match *row {
                Row::Marker { index, .. } => !file && all[index] == *problem,
                Row::File {
                    first, expanded, ..
                } => file && !expanded && all[first].path == problem.path,
            })
        };
        if let Some(row) = find(panel, true) {
            panel.toggle(row, all);
        }
        if let Some(row) = find(panel, false) {
            panel.select(row, all);
        }
        cx.notify();
    }

    pub(super) fn problem_key(
        &mut self,
        key: &gpui::Keystroke,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.bottom_visible || self.bottom != Bottom::Problems || self.picker.is_some() {
            return false;
        }
        let panel = &mut self.problem_view;
        let filter = panel.query.focus_handle(cx).is_focused(w);
        if !panel.focus.is_focused(w) && !filter || filter && panel.query.read(cx).is_composing() {
            return false;
        }
        let plain = key.modifiers == Default::default();
        let primary = key.modifiers == gpui::Modifiers::secondary_key(cx);
        match key.key.as_str() {
            "f" if primary => self.problem_command(FILTER, w, cx),
            "escape" if plain && filter && !panel.filter.text.is_empty() => {
                self.problem_command(CLEAR, w, cx)
            }
            "escape" if plain && filter => self.focus_problems(w, cx),
            "escape" if plain => self.focus_editor(w, cx),
            "down" if filter && (plain || primary) => self.focus_problems(w, cx),
            "enter" if plain => self.problem_command(OPEN, w, cx),
            _ if filter => return false,
            "enter" if primary || key.modifiers == gpui::Modifiers::control() => {
                self.problem_command(SIDE, w, cx)
            }
            "." if primary => self.problem_command(FIX, w, cx),
            "c" if primary => self.problem_command(COPY, w, cx),
            "up" | "down" | "home" | "end" | "left" | "right" | "space" if plain => {
                match panel.tree.cursor(&key.key) {
                    Some(tree::Move::Select(row)) => panel.select(row, &self.problems),
                    Some(tree::Move::Toggle(row)) => panel.toggle(row, &self.problems),
                    None => {}
                }
            }
            _ => return false,
        }
        cx.notify();
        true
    }
}
