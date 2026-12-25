//! Search the names of all files in the workspace from the field above the
//! file tree. Matches in closed folders count for the folder.
use super::*;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use workspace::names::{self, Found};

pub(in crate::workbench) struct Find {
    pub input: Entity<InputState>,
    pub open: bool,
    /// As the settings say, until a button changes it.
    fuzzy: Option<bool>,
    filter: Option<bool>,
    pub query: String,
    pub found: Option<Found>,
    search: Option<Search>,
}

/// Stops the search when another one takes its place.
struct Search(Arc<AtomicBool>);

impl Drop for Search {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

/// Wait until typing pauses.
const PAUSE: Duration = Duration::from_millis(80);

impl Find {
    pub fn new(w: &mut Window, cx: &mut Context<Workbench>) -> Self {
        let input = cx.new(|cx| InputState::new(w, cx).placeholder("Type to search"));
        cx.subscribe_here(&input, w, |app, _, event: &InputEvent, w, cx| match event {
            InputEvent::Change if app.explorer.find.open => app.search_names(PAUSE, cx),
            InputEvent::PressEnter { .. } => w.focus(&app.explorer.focus, cx),
            _ => {}
        })
        .detach();
        Self {
            input,
            open: false,
            fuzzy: None,
            filter: None,
            query: String::new(),
            found: None,
            search: None,
        }
    }

    pub fn searching(&self) -> bool {
        self.search.is_some()
    }
}

impl Workbench {
    pub(in crate::workbench) fn filters_files(&self) -> bool {
        let setting = "workbench.list.defaultFindMode";
        let chosen = self.explorer.find.filter;
        chosen.unwrap_or_else(|| self.settings.get(setting, "") == "filter")
    }

    pub(in crate::workbench) fn files_fuzzy(&self) -> bool {
        self.finds_fuzzy(self.explorer.find.fuzzy)
    }

    pub(in crate::workbench) fn find_in_files_tree(
        &mut self,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match id {
            tree_find::FIND if self.is_distant("The search for file names", cx) => {}
            tree_find::FIND if !self.workspace.project.is_empty() => {
                self.expanded = true;
                let find = &mut self.explorer.find;
                find.open = true;
                let input = find.input.clone();
                input.update(cx, |input, cx| input.select_all(w, cx));
                w.focus(&input.focus_handle(cx), cx);
                self.search_names(Duration::ZERO, cx);
            }
            tree_find::MODE => {
                self.explorer.find.filter = Some(!self.filters_files());
                self.show_found();
            }
            tree_find::MATCH => {
                self.explorer.find.fuzzy = Some(!self.files_fuzzy());
                self.search_names(Duration::ZERO, cx);
            }
            tree_find::CLOSE => {
                if self.explorer.find.input.focus_handle(cx).is_focused(w) {
                    w.focus(&self.explorer.focus, cx);
                }
                self.close_file_search();
            }
            _ => {}
        }
        cx.notify();
    }

    /// Everything is back as it was, but the file with the cursor has a row.
    pub(in crate::workbench) fn close_file_search(&mut self) {
        let find = &mut self.explorer.find;
        find.open = false;
        find.found = None;
        find.search = None;
        find.query.clear();
        if !self.workspace.filtered() {
            return;
        }
        self.workspace.filter(None);
        if let Some(cursor) = self.explorer.selection.cursor.clone() {
            self.workspace.reveal(&cursor);
            if let Some(ix) = self.workspace.position(&cursor) {
                self.tree_scroll.scroll_to_item(ix, ScrollStrategy::Nearest);
            }
        }
    }

    /// Files came or went.
    pub(super) fn search_names_again(&mut self, cx: &mut Context<Self>) {
        if self.explorer.find.open {
            self.search_names(Duration::ZERO, cx);
        }
    }

    fn search_names(&mut self, pause: Duration, cx: &mut Context<Self>) {
        let query = self.explorer.find.input.read(cx).value().to_string();
        let find = &mut self.explorer.find;
        find.search = None;
        cx.notify();
        if query.is_empty() {
            find.query.clear();
            find.found = None;
            return self.workspace.filter(None);
        }
        let stop = Arc::new(AtomicBool::new(false));
        find.search = Some(Search(stop.clone()));
        let fuzzy = self.files_fuzzy();
        let project = self.workspace.project.clone();
        let excludes = self.workspace.excludes.clone();
        cx.spawn(async move |this, cx| {
            if !pause.is_zero() {
                cx.background_executor().timer(pause).await;
            }
            let wanted = query.clone();
            let flag = stop.clone();
            let found = cx
                .background_spawn(async move {
                    names::find(&project, &excludes, &wanted, fuzzy, || {
                        flag.load(Ordering::Relaxed)
                    })
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                let Some(found) = found.filter(|_| !stop.load(Ordering::Relaxed)) else {
                    return;
                };
                let find = &mut app.explorer.find;
                find.search = None;
                find.found = Some(found);
                let other = find.query != query;
                find.query = query;
                app.show_found();
                if other {
                    app.go_to_found();
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn show_found(&mut self) {
        let shown = self.explorer.find.found.as_ref().map(Found::shown);
        self.workspace
            .filter(shown.filter(|_| self.filters_files()));
    }

    /// The rows that the keyboard stops at.
    pub(super) fn found_rows(&self) -> Vec<usize> {
        let Some(found) = &self.explorer.find.found else {
            return vec![];
        };
        let rows = self.workspace.rows().iter().enumerate();
        rows.filter(|(_, row)| {
            let hidden = || {
                found.inside(&row.path) > 0 || row.nested.iter().any(|file| found.is_match(file))
            };
            row.parts().any(|part| found.is_match(part)) || !row.expanded && hidden()
        })
        .map(|(ix, _)| ix)
        .collect()
    }

    /// Stay on a file that matches, or go to the next one.
    fn go_to_found(&mut self) {
        let stops = self.found_rows();
        let cursor = self.explorer.selection.cursor.as_ref();
        let current = cursor.and_then(|path| self.workspace.position(path));
        let from = current.unwrap_or(0);
        let next = stops.iter().find(|row| **row >= from).or(stops.first());
        if let Some(row) = next.copied().filter(|row| Some(*row) != current) {
            self.explorer
                .selection
                .select(&self.workspace, row, false, false);
        }
        if let Some(row) = next {
            self.tree_scroll
                .scroll_to_item(*row, ScrollStrategy::Nearest);
        }
    }

    /// Which letters of the name to mark.
    pub(in crate::workbench) fn found_letters(&self, path: &Path) -> Vec<usize> {
        let find = &self.explorer.find;
        if !find
            .found
            .as_ref()
            .is_some_and(|found| found.is_match(path))
        {
            return vec![];
        }
        names::letters(&name(path), &find.query, self.files_fuzzy()).unwrap_or_default()
    }

    /// How many matches are in a folder, while other files are shown too.
    pub(in crate::workbench) fn found_inside(&self, folder: &Path) -> usize {
        let found = self.explorer.find.found.as_ref();
        found
            .filter(|_| !self.workspace.filtered())
            .map_or(0, |found| found.inside(folder))
    }
}
