//! Independent query state for the Search sidebar and each Search Editor.
use super::*;
use crate::workbench::locale::Hint;
use crate::workspace::search::{self, Buffers, Match, Query};

pub(super) mod closed;
pub(super) mod commands;
pub(super) mod history;
pub(super) mod list;
pub(super) mod marks;
pub(super) mod results;

// GPUI single-line inputs strip tabs and line breaks. Expose a reversible
// escaped form only when the file contains these characters. Normal searches
// (especially regexes) keep their existing backslash semantics.
pub(super) fn display_query(term: &str) -> String {
    term.replace('\\', "\\\\")
        .replace('\n', "\\n")
        .replace('\t', "\\t")
}

fn decode_query(term: &str) -> String {
    let mut result = String::new();
    let mut chars = term.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.peek() {
                Some('n') => {
                    result.push('\n');
                    chars.next();
                    continue;
                }
                Some('t') => {
                    result.push('\t');
                    chars.next();
                    continue;
                }
                Some('\\') => {
                    chars.next();
                }
                _ => {}
            }
        }
        result.push(ch);
    }
    result
}

pub(super) struct Search {
    pub escaped: bool,
    pub query: Entity<InputState>,
    pub replacement: Entity<InputState>,
    pub include: Entity<InputState>,
    pub exclude: Entity<InputState>,
    pub replacing: bool,
    pub filters: bool,
    pub ignore_excludes: bool,
    pub only_open: bool,
    pub preserve_case: bool,
    pub case: bool,
    pub word: bool,
    pub regex: bool,
    pub matches: Vec<Match>,
    pub editor: Option<search::EditorOptions>,
    pub files: usize,
    pub truncated: bool,
    /// Where nobody could search, and why.
    pub note: Option<String>,
    pub searching: bool,
    pub applying: bool,
    pub review: Option<Box<replacement::Review>>,
    pub error: Option<String>,
    pub generation: u64,
    task: Option<Task<()>>,
}

impl Search {
    pub fn new(window: &mut Window, cx: &mut Context<Workbench>) -> Self {
        Self::from_query(Query::default(), window, cx)
    }

    pub fn from_query(settings: Query, window: &mut Window, cx: &mut Context<Workbench>) -> Self {
        let mut field = |hint, value: String| {
            cx.new(|cx| {
                InputState::new(window, cx)
                    .hint(hint, window, cx)
                    .default_value(value)
            })
        };
        let escaped = settings.term.contains(['\n', '\t']);
        let term = if escaped {
            display_query(&settings.term)
        } else {
            settings.term
        };
        let query = field("Search", term);
        let replacement = field("Replace", settings.replace.unwrap_or_default());
        let filters = settings.ignore_excludes
            || settings.only_open
            || !settings.include.is_empty()
            || !settings.exclude.is_empty();
        let include = field("files to include", settings.include);
        let exclude = field("files to exclude", settings.exclude);
        let id = query.entity_id().as_u64();
        for input in [&query, &replacement, &include, &exclude] {
            cx.subscribe_here(
                input,
                window,
                move |this, field, event: &InputEvent, w, cx| {
                    if matches!(event, InputEvent::Focus)
                        && let Some(page) = this.search_editor_mut(id)
                    {
                        page.last_input = Some(field.focus_handle(cx));
                    }
                    match event {
                        InputEvent::Change if this.search.id() != id => {
                            if this.search_on_type() {
                                this.search_editor_changed(id, true, w, cx);
                            }
                        }
                        InputEvent::Change if *field == this.search.replacement => {
                            this.replacement_typed(cx)
                        }
                        InputEvent::Change => this.search_typed(cx),
                        InputEvent::PressEnter { .. } if this.search.id() == id => {
                            this.remember_search(cx);
                            this.run_search(cx);
                        }
                        InputEvent::PressEnter { .. } => {
                            this.search_editor_changed(id, false, w, cx)
                        }
                        _ => {}
                    }
                },
            )
            .detach();
        }
        Self {
            escaped,
            query,
            replacement,
            include,
            exclude,
            replacing: false,
            filters,
            ignore_excludes: settings.ignore_excludes,
            only_open: settings.only_open,
            preserve_case: settings.preserve_case,
            case: settings.case,
            word: settings.word,
            regex: settings.regex,
            matches: vec![],
            editor: settings.editor,
            files: 0,
            truncated: false,
            note: None,
            searching: false,
            applying: false,
            review: None,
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
        self.review = None;
        self.applying = false;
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
            term: if self.escaped {
                decode_query(&self.query.read(cx).value())
            } else {
                self.query.read(cx).value().to_string()
            },
            include: self.include.read(cx).value().to_string(),
            exclude: self.exclude.read(cx).value().to_string(),
            regex: self.regex,
            ignore_excludes: self.ignore_excludes,
            only_open: self.only_open,
            preserve_case: self.preserve_case,
            rules: Default::default(),
            word: self.word,
            case: self.case,
            editor: self.editor.clone(),
            cells: Default::default(),
            replace: self
                .replacing
                .then(|| self.replacement.read(cx).value().to_string()),
        }
    }
}

/// A pattern that matches nearly everything waits longer for the next key.
fn typing_delay(query: &Query, period: u64) -> Duration {
    let regex = (query.regex).then(|| regex::Regex::new(&query.term).ok());
    let times = match regex.flatten() {
        Some(regex) => {
            let keys: String = (' '..='~').collect();
            match regex.find_iter(&keys).count() {
                0..50 => 1,
                50..100 => 5,
                _ => 10,
            }
        }
        None => 1,
    };
    Duration::from_millis(period.min(60_000) * times)
}

impl Workbench {
    pub(super) fn search_buffers(&mut self, only_open: bool, cx: &mut Context<Self>) -> Buffers {
        self.read_books(cx);
        let mut buffers: Buffers = (self.tabs.iter())
            .filter_map(|tab| {
                let doc = tab.doc()?;
                let path = doc.path.clone()?;
                let outside = self.workspace.project.folder(&path).is_none();
                if doc.preloaded && (only_open || outside) {
                    return None;
                }
                Some((path, (doc.version, doc.text.clone())))
            })
            .collect();
        let books = self.found.books.iter();
        buffers.books = books
            .map(|(path, reading)| (path.clone(), reading.book.clone()))
            .collect();
        for (path, book) in self.found.closed.books() {
            if !buffers.is_known(path) {
                buffers.books.insert(path.clone(), book.clone());
            }
        }
        buffers
    }

    /// Notice what changed in notebooks. Their results follow that.
    pub(super) fn read_books(&mut self, cx: &mut Context<Self>) {
        for path in self.read_notebooks(cx) {
            self.search_edited(&path, cx);
        }
    }

    pub(super) fn run_search(&mut self, cx: &mut Context<Self>) {
        let query = self.search.settings(cx);
        self.start_query(self.search.id(), query, false, cx);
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

    pub(super) fn search_on_type(&self) -> bool {
        self.settings.get("search.searchOnType", "") != false
    }

    /// A field of the view changed.
    pub(super) fn search_typed(&mut self, cx: &mut Context<Self>) {
        if self.search_on_type() {
            let query = self.search.settings(cx);
            self.start_query(self.search.id(), query, true, cx);
        }
    }

    /// The replacement belongs to the matches that are shown, even if another
    /// query is only typed so far.
    fn replacement_typed(&mut self, cx: &mut Context<Self>) {
        let typed = self.search.settings(cx);
        let query = match &self.found.asked {
            Some(asked) if !self.search_on_type() => Query {
                replace: typed.replace,
                preserve_case: typed.preserve_case,
                ..asked.clone()
            },
            _ => typed,
        };
        self.start_query(self.search.id(), query, true, cx);
    }

    pub(super) fn start_query(
        &mut self,
        id: u64,
        mut query: Query,
        typed: bool,
        cx: &mut Context<Self>,
    ) {
        if self.search.id() == id {
            query.cells = self.found.cells;
        }
        if self.search.id() == id && self.found.writing {
            // The files are changing right now. Look at them afterwards.
            self.found.postponed = true;
            return;
        }
        query.rules = self.search_rules();
        let period = self.settings.get("search.searchOnTypeDebouncePeriod", "");
        let delay = match typed {
            true => typing_delay(&query, period.as_u64().unwrap_or(300)),
            false => Duration::ZERO,
        };
        // Matches that stay the same remain in sight until they are found again.
        let quiet = self.search.id() == id && self.found.ask(&query);
        let Some(state) = self.search_state(id) else {
            return;
        };
        state.cancel();
        if !quiet {
            state.matches.clear();
            state.files = 0;
            state.truncated = false;
            state.note = None;
        }
        state.error = None;
        state.searching = !query.term.is_empty();
        let generation = state.generation;
        cx.notify();
        if !state.searching {
            return;
        }
        if self.search.id() == id {
            self.search_started(cx);
        }
        let task = cx.spawn(async move |this, cx| {
            if !delay.is_zero() {
                cx.background_executor().timer(delay).await;
            }
            let result = Self::find_text(&this, query, cx).await;
            let _ = this.update(cx, |this, cx| {
                let Some(state) = this.search_state(id) else {
                    return;
                };
                if generation != state.generation {
                    return;
                }
                state.searching = false;
                // Rows of the last frame no longer stand for the same matches.
                state.generation += 1;
                let mut found = result.unwrap_or_else(|error| {
                    state.error = Some(error.to_string());
                    Default::default()
                });
                state.note = found.note.take();
                if this.search.id() == id {
                    this.search.matches = found.hits;
                    this.search.truncated = found.truncated;
                    this.found.results.modified = found.modified;
                    this.search_finished(cx);
                    let words = this.search_words(cx);
                    this.speak(&words, cx);
                } else {
                    this.sort_for_editor(&mut found);
                    this.search_editor_finished(id, found, cx);
                }
                cx.notify();
            });
        });
        if let Some(state) = self.search_state(id) {
            state.task = Some(task);
        }
    }

    #[cfg(feature = "smoke")]
    pub(super) fn apply_matches(
        &mut self,
        index: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let hits = match index {
            Some(ix) => vec![self.search.matches[ix].clone()],
            None => self.search.matches.clone(),
        };
        self.apply_replacements(hits, window, cx);
    }

    pub(super) fn apply_replacements(
        &mut self,
        hits: Vec<Match>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.search.applying || hits.is_empty() {
            return;
        }
        if self.explorer.busy() {
            return self.message("warn", "Wait for the Explorer operation to finish.", cx);
        }
        let all = hits.len() == self.search.matches.len();
        if hits.iter().all(Match::fixed) {
            return self.message("warn", replacement::refusal(&hits), cx);
        }
        self.search.applying = true;
        cx.notify();
        let generation = self.search.generation;
        let text = self.search.replacement.read(cx).value();
        let sources = replacement::Sources::capture(self, &hits);
        let pending = cx.background_spawn(async move {
            let stamps = sources.verify()?;
            let hits = sources.settle(hits)?.into_iter();
            let (fixed, hits): (Vec<_>, Vec<_>) = hits.partition(Match::fixed);
            let files = hits.chunk_by(|a, b| a.path == b.path).count();
            let summary = (files > 0).then(|| replacement::summary(hits.len(), files, &text));
            let changes = search::changes(&hits, &sources.buffers)?;
            anyhow::Ok((changes, stamps, replacement::left_out(&fixed), summary))
        });
        cx.spawn_in(window, async move |this, cx| {
            let prepared = pending.await;
            let current = this.update_here(cx, |this, window, cx| {
                if this.search.generation != generation {
                    return false;
                }
                if this.search.review.take().is_some() {
                    window.focus(&this.search.replacement.focus_handle(cx), cx);
                }
                this.found.writing = true;
                this.join_changes();
                true
            });
            if !matches!(current, Ok(true)) {
                return;
            }
            let (mut left_out, mut summary) = (None, None);
            let (paths, error) = match prepared {
                Ok((changes, stamps, others, done)) => {
                    (left_out, summary) = (others, done);
                    Self::replace_files(&this, changes, stamps, cx).await
                }
                Err(error) => (vec![], Some(error.to_string())),
            };
            let _ = this.update_here(cx, |this, window, cx| {
                this.search.applying = false;
                this.found.writing = false;
                this.end_joined();
                this.found.notice = summary.filter(|_| all && error.is_none());
                // Files changed, or more matches may follow now that some are gone.
                let again = error.is_some() || this.search.truncated;
                if let Some(text) = error.or(left_out) {
                    this.message("warn", text, cx);
                }
                cx.notify();
                if std::mem::take(&mut this.found.postponed) || again {
                    this.run_search(cx);
                } else {
                    this.search_replaced(paths, window, cx);
                }
            });
        })
        .detach();
    }

    /// Change and save some files at a time. Tells which ones were changed.
    /// The files of these changes. All cells of a notebook are in one file.
    fn changed_texts(&self, changes: &[host::Change]) -> Vec<PathBuf> {
        let files = changes.iter().map(|change| self.text_file(&change.path));
        let mut files: Vec<_> = files.map(Path::to_owned).collect();
        files.dedup();
        files
    }

    async fn replace_files(
        this: &gpui::WeakEntity<Self>,
        changes: Vec<host::Change>,
        stamps: Vec<(PathBuf, Option<document::Stamp>)>,
        cx: &mut gpui::AsyncWindowContext,
    ) -> (Vec<PathBuf>, Option<String>) {
        const TOGETHER: usize = 20;
        let mut done = vec![];
        let files = this.read_with(cx, |app, _| app.changed_texts(&changes).len());
        let Ok(count) = files else {
            return (done, None);
        };
        let mut fresh = true;
        for (path, stamp) in stamps {
            fresh &= match crate::remote::is(&path) {
                true => crate::disk::newer(path, stamp).await.is_none(),
                false => document::Stamp::read(&path) == stamp,
            };
        }
        let mut rest = changes.into_iter();
        while fresh {
            let some: Vec<_> = rest.by_ref().take(TOGETHER).collect();
            if some.is_empty() {
                return (done, None);
            }
            let paths: Vec<_> = some.iter().map(|change| change.path.clone()).collect();
            let Ok(files) = distant::search::bring(this, &paths, cx).await else {
                return (done, None);
            };
            let Ok(paths) = this.read_with(cx, |app, _| app.changed_texts(&some)) else {
                return (done, None);
            };
            let saves = this.update_here(cx, |app, w, cx| {
                if count > TOGETHER {
                    let text = format!("Replacing… {} of {count} files", done.len());
                    app.found.notice = Some(text);
                    cx.notify();
                }
                crate::disk::with_all(files, || app.replace_edit(some, w, cx))
            });
            let Ok(saves) = saves else {
                return (done, None);
            };
            fresh = saves.is_some();
            for save in saves.into_iter().flatten() {
                let _ = save.recv().await;
            }
            let _ = this.update_here(cx, |app, w, cx| app.finish_replacements(w, cx));
            if fresh {
                done.extend(paths);
                done.dedup();
            }
            // Let the window draw and answer in between.
            cx.background_executor()
                .timer(Duration::from_millis(1))
                .await;
        }
        let error = match done.len() {
            0 => "Files changed or could not be edited. Nothing was replaced.".to_owned(),
            some => format!(
                "Replaced matches in {some} of {count} files. The others changed or could not \
                 be edited."
            ),
        };
        (done, Some(error))
    }
}

#[cfg(test)]
#[test]
fn only_general_patterns_wait_longer() {
    let delay = |term: &str, regex| {
        let query = Query {
            term: term.into(),
            regex,
            ..Default::default()
        };
        typing_delay(&query, 300).as_millis()
    };
    assert_eq!(delay(".", false), 300);
    assert_eq!(delay("[a-c]", true), 300);
    assert_eq!(delay("[a-z]|[A-Z]", true), 1_500);
    assert_eq!(delay("|", true), 1_500);
    assert_eq!(delay("(", true), 300);
}

#[cfg(test)]
#[test]
fn escaped_saved_queries_survive_single_line_inputs() {
    for raw in ["a\\b\nnext", "\tword\\n", "\\t\\\\\t", "\n\\"] {
        let displayed = display_query(raw);
        assert!(!displayed.contains(['\n', '\t']));
        assert_eq!(decode_query(&displayed), raw);
    }
}
