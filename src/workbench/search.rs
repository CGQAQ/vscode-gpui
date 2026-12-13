//! Independent query state for the Search sidebar and each Search Editor.
use super::*;
use crate::workspace::search::{self, Buffers, Match, Query};
use std::sync::Arc;

pub(super) struct Search {
    pub query: Entity<InputState>,
    pub replacement: Entity<InputState>,
    pub include: Entity<InputState>,
    pub exclude: Entity<InputState>,
    pub replacing: bool,
    pub filters: bool,
    pub case: bool,
    pub word: bool,
    pub regex: bool,
    pub matches: Vec<Match>,
    pub files: usize,
    pub truncated: bool,
    pub searching: bool,
    pub applying: bool,
    pub error: Option<String>,
    pub generation: u64,
    task: Option<Task<()>>,
}

impl Search {
    pub fn new(window: &mut Window, cx: &mut Context<Workbench>) -> Self {
        Self::from_query(Query::default(), window, cx)
    }

    pub fn from_query(settings: Query, window: &mut Window, cx: &mut Context<Workbench>) -> Self {
        let mut field = |placeholder, value: String| {
            cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(placeholder)
                    .default_value(value)
            })
        };
        let query = field("Search", settings.term);
        let replacement = field("Replace", settings.replace.unwrap_or_default());
        let filters = !settings.include.is_empty() || !settings.exclude.is_empty();
        let include = field("files to include", settings.include);
        let exclude = field("files to exclude", settings.exclude);
        let id = query.entity_id().as_u64();
        for input in [&query, &replacement, &include, &exclude] {
            cx.subscribe_in(
                input,
                window,
                move |this, field, event: &InputEvent, w, cx| {
                    if matches!(event, InputEvent::Focus)
                        && let Some(page) = this.search_editor_mut(id)
                    {
                        page.last_input = Some(field.focus_handle(cx));
                    }
                    if matches!(event, InputEvent::Change | InputEvent::PressEnter { .. }) {
                        if this.search.id() == id {
                            this.run_search(cx);
                        } else {
                            this.search_editor_changed(id, w, cx);
                        }
                    }
                },
            )
            .detach();
        }
        Self {
            query,
            replacement,
            include,
            exclude,
            replacing: false,
            filters,
            case: settings.case,
            word: settings.word,
            regex: settings.regex,
            matches: vec![],
            files: 0,
            truncated: false,
            searching: false,
            applying: false,
            error: None,
            generation: 0,
            task: None,
        }
    }

    pub fn focused(&self, window: &Window, cx: &gpui::App) -> bool {
        [&self.query, &self.replacement, &self.include, &self.exclude]
            .iter()
            .any(|input| input.focus_handle(cx).is_focused(window))
    }

    pub fn id(&self) -> u64 {
        self.query.entity_id().as_u64()
    }

    pub fn cancel(&mut self) {
        self.task = None;
        self.generation += 1;
        self.searching = false;
    }

    pub fn result_summary(&self) -> String {
        let count = self.matches.len();
        format!(
            "{count} {} in {} {}",
            if count == 1 { "result" } else { "results" },
            self.files,
            if self.files == 1 { "file" } else { "files" }
        )
    }

    pub fn settings(&self, cx: &gpui::App) -> Query {
        Query {
            term: self.query.read(cx).value().to_string(),
            include: self.include.read(cx).value().to_string(),
            exclude: self.exclude.read(cx).value().to_string(),
            regex: self.regex,
            word: self.word,
            case: self.case,
            replace: self
                .replacing
                .then(|| self.replacement.read(cx).value().to_string()),
        }
    }
}

impl Workbench {
    fn search_buffers(&self) -> Buffers {
        self.tabs
            .iter()
            .filter_map(|tab| {
                let doc = tab.doc()?;
                Some((doc.path.clone()?, (doc.version, doc.text.clone())))
            })
            .collect()
    }

    pub(super) fn run_search(&mut self, cx: &mut Context<Self>) {
        self.run_query(self.search.id(), cx);
    }

    // The query entity survives tab moves. Never route a late result by active
    // editor, group or index, which may now belong to another query.
    fn search_state(&mut self, id: u64) -> Option<&mut Search> {
        if self.search.id() == id {
            Some(&mut self.search)
        } else {
            Some(&mut self.search_editor_mut(id)?.search)
        }
    }

    pub(super) fn run_query(&mut self, id: u64, cx: &mut Context<Self>) {
        let Some(state) = self.search_state(id) else {
            return;
        };
        let query = state.settings(cx);
        state.cancel();
        state.matches.clear();
        state.files = 0;
        state.error = None;
        state.truncated = false;
        state.applying = false;
        state.searching = !query.term.is_empty();
        let generation = state.generation;
        cx.notify();
        if !state.searching {
            return;
        }
        let root = self.workspace.project.clone();
        let task = cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(220))
                .await;
            let Ok((buffers, settings)) =
                this.read_with(cx, |this, _| (this.search_buffers(), this.settings.clone()))
            else {
                return;
            };
            // Dropping the task also asks an in-flight walk to stop.
            let guard = Arc::new(());
            let weak = Arc::downgrade(&guard);
            let result = cx
                .background_spawn(async move {
                    search::find_all(
                        &root,
                        &query,
                        &buffers,
                        |path| settings.default_encoding(Some(path)).encoding,
                        || weak.strong_count() == 0,
                    )
                })
                .await;
            drop(guard);
            let _ = this.update(cx, |this, cx| {
                let Some(state) = this.search_state(id) else {
                    return;
                };
                if generation != state.generation {
                    return;
                }
                state.searching = false;
                match result {
                    Ok(found) => {
                        state.matches = found.hits;
                        state.files = found.files;
                        state.truncated = found.truncated;
                    }
                    Err(error) => state.error = Some(error.to_string()),
                }
                if let Some(page) = this.search_editor_mut(id) {
                    page.index_results();
                }
                cx.notify();
            });
        });
        if let Some(state) = self.search_state(id) {
            state.task = Some(task);
        }
    }

    pub(super) fn replace_matches(
        &mut self,
        index: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let state = &self.search;
        if state.matches.is_empty()
            || !state.replacing
            || state.applying
            || (index.is_none() && state.truncated)
        {
            return;
        }
        let count = if index.is_some() {
            1
        } else {
            state.matches.len()
        };
        let files = if index.is_some() { 1 } else { state.files };
        let matches = if count == 1 { "match" } else { "matches" };
        let documents = if files == 1 { "file" } else { "files" };
        let prompt = window.prompt(
            PromptLevel::Warning,
            &format!("Replace {count} {matches} in {files} {documents}?"),
            Some("Review the unsaved edits in text tabs. You can undo them per file."),
            &["Replace", "Cancel"],
            cx,
        );
        let generation = state.generation;
        self.search.applying = true;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let accepted = matches!(prompt.await, Ok(0));
            let _ = this.update_in(cx, |this, window, cx| {
                if generation != this.search.generation {
                    return;
                }
                if accepted {
                    this.apply_matches(index, window, cx);
                } else {
                    this.search.applying = false;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(super) fn apply_matches(
        &mut self,
        index: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let state = &self.search;
        let hits = match index {
            Some(ix) => vec![state.matches[ix].clone()],
            None => state.matches.clone(),
        };
        let generation = state.generation;
        let buffers = self.search_buffers();
        let pending = cx.background_spawn(async move { search::changes(&hits, &buffers) });
        cx.spawn_in(window, async move |this, cx| {
            let result = pending.await;
            let _ = this.update_in(cx, |this, window, cx| {
                if this.search.generation != generation {
                    return;
                }
                this.search.applying = false;
                match result {
                    Err(error) => this.message("error", error.to_string(), cx),
                    Ok(changes) => {
                        let count = changes.len();
                        if this.replace_edit(changes, window, cx) {
                            if count > 0 {
                                this.refresh_search_editors(cx);
                            }
                            this.message(
                                "info",
                                match count {
                                    0 => "No changes needed.".to_string(),
                                    1 => "Updated one file.".to_string(),
                                    _ => format!("Updated {count} files."),
                                },
                                cx,
                            );
                        } else {
                            this.message(
                                "warn",
                                "Files changed or could not be edited. Nothing was replaced.",
                                cx,
                            );
                        }
                    }
                }
                this.run_search(cx);
            });
        })
        .detach();
    }
}
