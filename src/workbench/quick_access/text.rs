//! `%` searches the text of all files and lists the first matches.
use super::*;
use crate::workspace::search::{self, Match, Query};
use std::sync::Arc;

pub const SHOW: &str = "workbench.action.quickTextSearch";
const MOST_FILES: usize = 30;
const PER_FILE: usize = 10;

#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub path: PathBuf,
    pub start: Pos,
    pub end: Pos,
}

#[derive(Default)]
pub struct State {
    pub asked: String,
    pub searching: bool,
    hits: Vec<Match>,
    error: Option<String>,
    accept: Option<How>,
    task: Option<Task<()>>,
}

impl State {
    pub fn wait(&mut self, how: How) -> bool {
        if self.searching {
            self.accept = Some(how);
        }
        self.searching
    }
}

/// The matches by file. The file in the editor comes first.
fn by_file<'a>(hits: &'a [Match], active: Option<&Path>) -> Vec<&'a [Match]> {
    let mut files: Vec<_> = hits.chunk_by(|a, b| a.path == b.path).collect();
    files.sort_by_key(|group| Some(group[0].path.as_path()) != active);
    files
}

impl Workbench {
    pub(super) fn list_text(&mut self, text: &str, cx: &mut Context<Self>) {
        if self.authority().is_some() {
            let mut list = List::default();
            list.add(Row::Note, distant::NOT_YET, "");
            return self.show_rows(list, cx);
        }
        let term = text.strip_prefix('%').unwrap_or(text);
        if self.quick.text.asked != term {
            self.ask_text(term.to_owned(), cx);
        }
        if self.quick.text.searching {
            // The old matches stay until the new ones are there.
            return cx.notify();
        }
        let mut list = List::default();
        let state = &self.quick.text;
        if let Some(error) = &state.error {
            list.add(Row::Note, error, "");
        } else if state.hits.is_empty() && !term.is_empty() {
            list.add(Row::Note, "No matching results", "");
        }
        let origin = self.active_path();
        let files = by_file(&state.hits, origin);
        for (ix, group) in files.iter().enumerate() {
            if ix == MOST_FILES {
                list.add(Row::More(None), "See More Files", "");
                list.last().glyph = Some(icons::SEARCH);
                break;
            }
            let path = &group[0].path;
            let file = files::Known::new(&self.workspace.project, path.clone());
            file.header(&mut list);
            for (ix, hit) in group.iter().enumerate() {
                if ix == PER_FILE {
                    list.add(Row::More(Some(path.clone())), "More", "");
                    list.last().glyph = Some(icons::SEARCH);
                    break;
                }
                let place = Place {
                    path: path.clone(),
                    start: hit.start,
                    end: hit.end,
                };
                let line = format!(":{}", hit.start.line + 1);
                let title = hit.text.replace(['\n', '\r', '\t'], " ");
                list.add(Row::Hit(place), title, line);
                list.last().marks = vec![hit.highlight.clone()];
            }
        }
        self.show_rows(list, cx);
    }

    fn ask_text(&mut self, term: String, cx: &mut Context<Self>) {
        let state = &mut self.quick.text;
        // Dropping the task also stops a search on the way.
        state.task = None;
        state.asked = term.clone();
        state.error = None;
        state.accept = None;
        state.searching = !term.is_empty();
        if term.is_empty() {
            state.hits.clear();
            return;
        }
        let query = Query {
            term: term.clone(),
            rules: self.search_rules(),
            ..Default::default()
        };
        let task = cx.spawn(async move |this, cx| {
            let delay = Duration::from_millis(75);
            cx.background_executor().timer(delay).await;
            let Ok((root, excludes, buffers, settings)) = this.read_with(cx, |app, _| {
                let workspace = &app.workspace;
                (
                    workspace.project.clone(),
                    workspace.excludes.clone(),
                    app.search_buffers(false),
                    app.settings.clone(),
                )
            }) else {
                return;
            };
            let guard = Arc::new(());
            let weak = Arc::downgrade(&guard);
            let result = cx.background_spawn(async move {
                let encoding = |path: &Path| settings.default_encoding(Some(path)).encoding;
                let stopped = || weak.strong_count() == 0;
                search::find_all(&root, &excludes, &query, &buffers, encoding, stopped)
            });
            let result = result.await;
            drop(guard);
            let _ = this.update(cx, |app, cx| {
                if app.quick.text.asked != term {
                    return;
                }
                let mut found = result.unwrap_or_else(|error| {
                    app.quick.text.error = Some(error.to_string());
                    Default::default()
                });
                app.sort_for_editor(&mut found);
                let state = &mut app.quick.text;
                state.hits = found.hits;
                state.searching = false;
                let accept = state.accept.take();
                if matches!(app.picker, Some(Picker::Text)) {
                    app.filter(cx);
                    if let Some(how) = accept {
                        app.accept_later(how, cx);
                    }
                }
            });
        });
        self.quick.text.task = Some(task);
    }

    /// Go on in the Search view, at the matches of a file.
    pub(super) fn search_view_for(
        &mut self,
        path: Option<PathBuf>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let term = self.quick.text.asked.clone();
        self.search_in_view(term, path, w, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_of_the_active_file_come_first() {
        let dir = tempfile::tempdir().unwrap();
        let root = workspace::canonicalize(dir.path()).unwrap();
        for name in ["a.txt", "b.txt", "c.txt"] {
            std::fs::write(root.join(name), "cat\ncat").unwrap();
        }
        let query = Query {
            term: "cat".into(),
            ..Default::default()
        };
        let buffers = Default::default();
        let found = search::find(&root, &query, &buffers, || false).unwrap();
        let names = |active: Option<&Path>| {
            let files = by_file(&found.hits, active);
            let file = |group: &&[Match]| (name(&group[0].path), group.len());
            files.iter().map(file).collect::<Vec<_>>()
        };
        let file = |name: &str| (name.to_owned(), 2);
        assert_eq!(names(None), ["a.txt", "b.txt", "c.txt"].map(file));
        let active = root.join("b.txt");
        assert_eq!(names(Some(&active)), ["b.txt", "a.txt", "c.txt"].map(file));
    }
}
