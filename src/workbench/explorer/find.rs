//! Search the names of all files in the workspace from the field above the
//! file tree. Matches in closed folders count for the folder.
use super::*;
use crate::remote::{self, known, provided};
use crate::workbench::locale::Hint;
use gpui::{AsyncApp, WeakEntity};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use workspace::names::{self, Found, Listed};

/// Files elsewhere that change all the time are listed only so often.
const AGAIN: Duration = Duration::from_secs(1);

/// The files of folders that aren't on this computer.
#[derive(Default)]
struct Elsewhere {
    names: Arc<Listed>,
    /// Why some are missing.
    note: Option<String>,
}

pub(in crate::workbench) struct Find {
    pub input: Entity<InputState>,
    pub open: bool,
    /// As the settings say, until a button changes it.
    fuzzy: Option<bool>,
    filter: Option<bool>,
    pub query: String,
    pub found: Option<Found>,
    search: Option<Search>,
    elsewhere: Option<Elsewhere>,
    /// All letters wait for the first list. Later ones replace it.
    listing: Option<Task<()>>,
    /// Something has changed since somebody asked for the list.
    outdated: bool,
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
        let input = cx.new(|cx| InputState::new(w, cx).hint("Type to search", w, cx));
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
            elsewhere: None,
            listing: None,
            outdated: false,
        }
    }

    pub fn searching(&self) -> bool {
        self.search.is_some() || self.waits()
    }

    fn waits(&self) -> bool {
        self.listing.is_some() && self.elsewhere.is_none()
    }

    /// Why matches are missing.
    pub fn note(&self) -> Option<&str> {
        self.elsewhere.as_ref()?.note.as_deref()
    }
}

impl Workbench {
    pub(in crate::workbench) fn filters_files(&self) -> bool {
        self.hides_rest(self.explorer.find.filter)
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
            tree_find::FIND if !self.workspace.project.is_empty() => {
                self.expanded = true;
                let find = &mut self.explorer.find;
                find.open = true;
                let input = find.input.clone();
                input.update(cx, |input, cx| input.select_all(w, cx));
                w.focus(&input.focus_handle(cx), cx);
                self.list_elsewhere(Duration::ZERO, cx);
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
        (find.listing, find.elsewhere, find.outdated) = (None, None, false);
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
    pub(in crate::workbench) fn search_names_again(&mut self, cx: &mut Context<Self>) {
        if self.explorer.find.open {
            self.list_elsewhere(Duration::ZERO, cx);
            self.search_names(Duration::ZERO, cx);
        }
    }

    /// Ask for the files that aren't on this computer. The search goes on once
    /// they are here.
    fn list_elsewhere(&mut self, pause: Duration, cx: &mut Context<Self>) {
        let mut folders = self.workspace.project.folders.iter();
        let find = &mut self.explorer.find;
        if !folders.any(|folder| remote::is(&folder.path)) {
            (find.listing, find.elsewhere) = (None, None);
            return;
        }
        // A slow list would never end if each change started it again.
        if find.listing.is_some() {
            find.outdated = true;
            return;
        }
        find.listing = Some(cx.spawn(async move |this, cx| {
            if !pause.is_zero() {
                cx.background_executor().timer(pause).await;
            }
            let _ = this.update(cx, |app, _| app.explorer.find.outdated = false);
            let elsewhere = Self::names_elsewhere(&this, cx).await;
            let _ = this.update(cx, |app, cx| {
                let find = &mut app.explorer.find;
                (find.elsewhere, find.listing) = (Some(elsewhere), None);
                if find.outdated {
                    app.list_elsewhere(AGAIN, cx);
                }
                app.search_names(Duration::ZERO, cx);
            });
        }));
    }

    async fn names_elsewhere(this: &WeakEntity<Self>, cx: &mut AsyncApp) -> Elsewhere {
        let ignored = this.read_with(cx, |app, _| {
            app.settings.get("explorer.excludeGitIgnore", "") != true
        });
        let answer = Self::names_there(this, ignored.unwrap_or_default(), cx).await;
        let found = this.read_with(cx, |app, _| {
            let project = &app.workspace.project;
            let (paths, unable, note) = match answer {
                Ok(names) => {
                    let note = distant::search::named(project, &names.unable).map(|(names, _)| {
                        format!("No extension can find files in {names} by name, so only folders that were open before count.")
                    });
                    (names.paths, Some(names.unable), note)
                }
                Err(error) => (vec![], None, Some(format!("{error:#}"))),
            };
            let mut names = names::listed(project, paths);
            // What the tree had is known without anybody's help.
            for folder in &project.folders {
                let root = &folder.path;
                let scheme = provided::scheme(root);
                let has_list = unable.as_ref().is_some_and(|unable| {
                    !unable.iter().any(|unable| scheme == Some(unable))
                });
                if has_list || !remote::is(root) {
                    continue;
                }
                let shown = |(path, is_folder): &(PathBuf, bool)| {
                    app.workspace.excludes.shows(root, path, *is_folder)
                };
                names.extend(known::below(root).into_iter().filter(shown));
            }
            Elsewhere {
                names: names.into(),
                note,
            }
        });
        found.unwrap_or_default()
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
        if find.waits() {
            return;
        }
        let stop = Arc::new(AtomicBool::new(false));
        find.search = Some(Search(stop.clone()));
        let fuzzy = self.files_fuzzy();
        let project = self.workspace.project.clone();
        let excludes = self.workspace.excludes.clone();
        let elsewhere = self.explorer.find.elsewhere.as_ref();
        let elsewhere = elsewhere.map(|all| all.names.clone()).unwrap_or_default();
        cx.spawn(async move |this, cx| {
            if !pause.is_zero() {
                cx.background_executor().timer(pause).await;
            }
            let wanted = query.clone();
            let flag = stop.clone();
            let found = cx
                .background_spawn(async move {
                    names::find(&project, &excludes, &elsewhere, &wanted, fuzzy, || {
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
