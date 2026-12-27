//! One transient review for the current sidebar query. A new query drops both
//! the selection and the in-flight diff. No previews enter the editor history.
use super::*;
use crate::workspace::search::{self, Buffers, Match};
use anyhow::{Result, ensure};
use std::ops::Range;

pub(super) const REVIEW: &str = "search.reviewReplacements";
pub(super) const CANCEL: &str = "search.cancel";

#[derive(Clone, Copy)]
pub(super) enum Action {
    Focus(usize),
    Toggle(usize),
    All,
    Apply,
    Cancel,
}

#[derive(Clone, Copy)]
pub(super) struct Row {
    pub file: usize,
    pub hit: Option<usize>,
}

pub(super) struct Review {
    pub rows: Vec<Row>,
    /// The matches of each file, or of each cell in a notebook.
    pub files: Vec<Range<usize>>,
    pub checked: Vec<bool>,
    /// Whether a match can be chosen here at all.
    listed: Vec<bool>,
    /// The same number for entries of the same file.
    places: Vec<usize>,
    pub cursor: usize,
    pub scroll: UniformListScrollHandle,
    pub diff: Option<diff::DiffEditor>,
    pub error: Option<String>,
    task: Option<Task<()>>,
    revision: u64,
}

/// What a cell of a notebook shows is no text that could change.
fn can_have_text(hit: &Match) -> bool {
    hit.cell.as_ref().is_none_or(search::cells::InCell::is_text)
}

impl Review {
    fn new(hits: &[Match], truncated: bool) -> Option<Self> {
        let mut rows = Vec::new();
        let mut files = Vec::new();
        let mut places = Vec::new();
        let mut listed = vec![false; hits.len()];
        let mut first = 0;
        for (place, group) in hits.chunk_by(|a, b| a.path == b.path).enumerate() {
            for group in group.chunk_by(|a, b| a.source() == b.source()) {
                let indices = first..first + group.len();
                first = indices.end;
                if !can_have_text(&group[0]) {
                    continue;
                }
                let file = files.len();
                rows.push(Row { file, hit: None });
                rows.extend(indices.clone().map(|i| Row { file, hit: Some(i) }));
                listed[indices.clone()].fill(true);
                files.push(indices);
                places.push(place);
            }
        }
        rows.first()?;
        Some(Self {
            rows,
            files,
            listed,
            places,
            // Never silently turn a truncated search into Replace All.
            checked: (hits.iter())
                .map(|hit| !truncated && !hit.fixed())
                .collect(),
            cursor: 0,
            scroll: UniformListScrollHandle::new(),
            diff: None,
            error: None,
            task: None,
            revision: 0,
        })
    }

    pub fn current(&self) -> usize {
        self.rows[self.cursor].file
    }

    pub fn range(&self, row: Row) -> Range<usize> {
        row.hit
            .map_or_else(|| self.files[row.file].clone(), |i| i..i + 1)
    }

    /// How many matches are chosen, and in how many files.
    pub fn counts(&self) -> (usize, usize) {
        let hits = self.checked.iter().filter(|&&v| v).count();
        let files = self.files.iter().zip(&self.places);
        let files = files.filter(|(range, _)| self.checked[(*range).clone()].contains(&true));
        let mut files: Vec<_> = files.map(|(_, place)| *place).collect();
        files.dedup();
        (hits, files.len())
    }

    /// How many matches there are to choose from.
    pub fn total(&self) -> usize {
        self.files.iter().map(Range::len).sum()
    }

    pub fn can_apply(&self) -> bool {
        self.task.is_none() && self.error.is_none() && self.checked.contains(&true)
    }

    fn selected(&self, hits: &[Match], range: Range<usize>) -> Vec<Match> {
        range
            .filter(|&i| self.checked[i])
            .map(|i| hits[i].clone())
            .collect()
    }

    fn toggle(&mut self, range: Range<usize>) {
        let listed: Vec<_> = range.filter(|&ix| self.listed[ix]).collect();
        let on = listed.iter().any(|&ix| !self.checked[ix]);
        for ix in listed {
            self.checked[ix] = on;
        }
    }

    fn navigate(&self, key: &str) -> Option<usize> {
        let file = self.current();
        Some(match key {
            "up" => self.cursor.saturating_sub(1),
            "down" => (self.cursor + 1).min(self.rows.len() - 1),
            "home" => 0,
            "end" => self.rows.len() - 1,
            "left" | "right" => {
                let file = if key == "left" {
                    file.saturating_sub(1)
                } else {
                    (file + 1).min(self.files.len() - 1)
                };
                return self.rows.iter().position(|row| row.file == file);
            }
            _ => return None,
        })
    }

    // Use the line in the proposed document, accounting for earlier checked
    // multiline replacements in the same file. Unchecked matches scroll too.
    fn reveal(&self, hits: &[Match]) {
        let (Some(diff), Some(index)) = (&self.diff, self.rows[self.cursor].hit) else {
            return;
        };
        let mut line = hits[index].start.line;
        for i in self.files[self.current()].start..index {
            if self.checked[i] {
                line -= hits[i].end.line - hits[i].start.line;
                line += hits[i].replacement_lines;
            }
        }
        let pos = Pos { line, character: 0 };
        diff.reveal(pos, pos, 1);
    }
}

// Search hits from open buffers contain a version and normalized text hash.
// Also check their backing files, which can change independently of a dirty
// model. Closed files are checked again by stage_changes at commit time.
pub(super) struct Sources {
    pub buffers: Buffers,
    saved: BTreeMap<PathBuf, document::FileContents>,
    /// What the matches answer.
    query: search::Query,
    settings: settings::Settings,
}

impl Sources {
    pub fn capture(app: &Workbench, hits: &[Match]) -> Self {
        let mut buffers = Buffers::new();
        let mut saved = BTreeMap::new();
        for group in hits.chunk_by(|a, b| a.path == b.path) {
            let path = &group[0].path;
            if let Some(reading) = app.found.books.get(path) {
                let book = reading.book.clone();
                buffers.books.insert(path.clone(), book);
            }
            if let Some(doc) = app.index(path).and_then(|ix| app.tabs[ix].doc()) {
                buffers.insert(path.clone(), (doc.version, doc.text.clone()));
                saved.insert(path.clone(), doc.saved.clone());
            }
        }
        Self {
            buffers,
            saved,
            query: app.found.asked.clone().unwrap_or_default(),
            settings: app.settings.clone(),
        }
    }

    /// Read files of another computer, which a search only shows.
    pub fn settle(&self, hits: Vec<Match>) -> Result<Vec<Match>> {
        search::settle(&self.query, hits, &self.buffers, |path| {
            self.settings.default_encoding(Some(path)).encoding
        })
    }

    pub fn verify(&self) -> Result<Vec<(PathBuf, Option<document::Stamp>)>> {
        self.saved
            .iter()
            .map(|(path, saved)| {
                ensure!(
                    workspace::canonicalize(path)? == *path,
                    "File path changed. Refresh Search."
                );
                let current = document::read_as(path, Some(saved.encoding), saved.encoding)?;
                ensure!(
                    current.same_bytes(saved),
                    "{} changed on disk. Refresh Search before replacing.",
                    crate::remote::label(path)
                );
                Ok((path.clone(), current.stamp))
            })
            .collect()
    }
}

/// What a replacement leaves out, and why. Everybody can see that a text did
/// not change which a cell only shows.
pub(super) fn left_out(hits: &[Match]) -> Option<String> {
    const SHOWN: usize = 3;
    let files = hits.chunk_by(|a, b| a.path == b.path);
    let files = files.filter(|group| group[0].cell.is_none());
    let mut names: Vec<_> = files.map(|group| name(&group[0].path)).collect();
    names.dedup();
    let more = names.len().saturating_sub(SHOWN);
    let (stay, them) = match names.len() {
        0 => return None,
        1 => ("stays as it is", "it"),
        _ => ("stay as they are", "them"),
    };
    names.truncate(SHOWN);
    if more > 0 {
        names.push(format!("{more} more"));
    }
    let last = names.pop()?;
    let names = match names.is_empty() {
        true => last,
        false => format!("{} and {last}", names.join(", ")),
    };
    Some(format!(
        "{names} {stay}, because an editor can't open {them}."
    ))
}

/// Why none of these matches can be replaced.
pub(super) fn refusal(hits: &[Match]) -> String {
    let cells = "Only the text of cells can be replaced, not what they show.";
    left_out(hits).unwrap_or_else(|| cells.to_owned())
}

fn question(hits: usize, files: usize, replacement: &str) -> String {
    format!("Replace {}?", amount(hits, files, replacement))
}

pub(super) fn summary(hits: usize, files: usize, replacement: &str) -> String {
    format!("Replaced {}.", amount(hits, files, replacement))
}

fn amount(hits: usize, files: usize, replacement: &str) -> String {
    let hits = match hits {
        1 => "1 occurrence".to_owned(),
        _ => format!("{hits} occurrences"),
    };
    let files = match files {
        1 => "1 file".to_owned(),
        _ => format!("{files} files"),
    };
    let short: String = replacement.chars().take(100).collect();
    let more = if short.len() < replacement.len() {
        "…"
    } else {
        ""
    };
    match short.is_empty() {
        true => format!("{hits} across {files}"),
        false => format!("{hits} across {files} with '{short}{more}'"),
    }
}

impl Workbench {
    /// Replace all matches after one question, without a preview.
    fn confirm_replacements(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let state = &self.search;
        let text = state.replacement.read(cx).value();
        let (fixed, hits): (Vec<_>, Vec<_>) =
            (state.matches.iter().cloned()).partition(Match::fixed);
        if hits.is_empty() {
            return self.apply_replacements(fixed, w, cx);
        }
        let files = hits.chunk_by(|a, b| a.path == b.path).count();
        let question = question(hits.len(), files, &text);
        let generation = state.generation;
        let answer = w.ask(
            PromptLevel::Info,
            &question,
            None,
            &["Replace", "Cancel"],
            cx,
        );
        cx.spawn_in(w, async move |this, cx| {
            let accepted = matches!(answer.await, Ok(0));
            let _ = this.update_here(cx, |app, w, cx| {
                if accepted && app.search.generation == generation {
                    app.apply_replacements(app.search.matches.clone(), w, cx);
                }
            });
        })
        .detach();
    }

    pub(super) fn review_replacements(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let state = &self.search;
        if !state.replacing || state.applying || state.searching || state.review.is_some() {
            return;
        }
        let Some(review) = Review::new(&state.matches, state.truncated) else {
            if !state.matches.is_empty() {
                self.message("warn", refusal(&state.matches), cx);
            }
            return;
        };
        let preview = "search.useReplacePreview";
        if !state.truncated && self.settings.get(preview, "") == false {
            return self.confirm_replacements(window, cx);
        }
        self.cancel_inline(false, cx);
        self.cancel_completion(cx);
        self.dismiss_signature(cx);
        self.language_status.dismiss();
        self.show_side(Sidebar::Search, window, cx);
        window.focus(&self.focus, cx);
        self.search.review = Some(Box::new(review));
        self.refresh_replacement(cx);
    }

    fn refresh_replacement(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        let state = &self.search;
        let generation = state.generation;
        let Some(review) = &state.review else {
            return;
        };
        let hits = review.selected(&state.matches, review.files[review.current()].clone());
        let sources = Sources::capture(self, &hits);
        let review = self.search.review.as_mut().unwrap();
        review.error = None;
        review.diff = None;
        review.task = None;
        review.revision += 1;
        let revision = review.revision;
        if hits.is_empty() {
            return;
        }
        review.task = Some(cx.spawn(async move |this, cx| {
            // Debounce rapid arrow-key navigation before decoding and diffing.
            cx.background_executor()
                .timer(Duration::from_millis(45))
                .await;
            let result = cx
                .background_spawn(async move {
                    sources.verify()?;
                    let hits = sources.settle(hits)?;
                    let file = search::preview(&hits, &sources.buffers)?;
                    anyhow::Ok(diff::Prepared::new(file.before.to_string(), file.after))
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                let state = &mut app.search;
                if state.generation != generation {
                    return;
                }
                let Some(review) = state.review.as_mut().filter(|r| r.revision == revision) else {
                    return;
                };
                review.task = None;
                match result {
                    Ok(prepared) => {
                        review.diff = Some(diff::DiffEditor::new(
                            "Replace Preview".into(),
                            String::new(),
                            String::new(),
                            prepared,
                        ));
                        review.reveal(&state.matches);
                    }
                    Err(err) => review.error = Some(err.to_string()),
                }
                cx.notify();
            });
        }));
    }

    pub(super) fn replacement_action(
        &mut self,
        action: Action,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let state = &mut self.search;
        let Some(review) = state.review.as_mut() else {
            return;
        };
        let old = review.current();
        match action {
            Action::Cancel => {
                state.cancel();
                window.focus(&state.replacement.focus_handle(cx), cx);
                self.search_missed(cx);
                cx.notify();
                return;
            }
            _ if state.applying => return,
            Action::Apply => {
                if review.can_apply() {
                    let hits = review.selected(&state.matches, 0..state.matches.len());
                    self.apply_replacements(hits, window, cx);
                }
                return;
            }
            Action::All => review.toggle(0..review.checked.len()),
            Action::Toggle(i) | Action::Focus(i) => {
                let Some(&row) = review.rows.get(i) else {
                    return;
                };
                review.cursor = i;
                review.scroll.scroll_to_item(i, ScrollStrategy::Nearest);
                if matches!(action, Action::Toggle(_)) {
                    review.toggle(review.range(row));
                } else if old == row.file {
                    review.reveal(&state.matches);
                    cx.notify();
                    return;
                }
            }
        }
        self.refresh_replacement(cx);
    }

    pub(super) fn cancel_sidebar_search(&mut self, cx: &mut Context<Self>) {
        if self.search.searching {
            self.search.cancel();
            self.search.matches.clear();
            self.search.files = 0;
            self.found.clear();
            self.search.error = Some("Search cancelled.".into());
            cx.notify();
        }
    }

    pub(super) fn replacement_key(
        &mut self,
        key: &gpui::Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.picker.is_some() {
            return false;
        }
        let plain = key.modifiers == Default::default();
        let Some(review) = &self.search.review else {
            if key.key == "escape"
                && plain
                && self.search.searching
                && self.search.focused(window, cx)
                && ![
                    &self.search.query,
                    &self.search.replacement,
                    &self.search.include,
                    &self.search.exclude,
                ]
                .iter()
                .any(|i| i.read(cx).is_composing())
            {
                self.cancel_sidebar_search(cx);
                return true;
            }
            return false;
        };
        let primary = gpui::Modifiers::secondary_key(cx);
        let action = match key.key.as_str() {
            "escape" if plain => Action::Cancel,
            "enter" if key.modifiers == primary => Action::Apply,
            "space" if plain => Action::Toggle(review.cursor),
            "a" if key.modifiers == primary => Action::All,
            "f5" if key.modifiers.alt => {
                if let Some(diff) = &review.diff {
                    diff.navigate(!key.modifiers.shift);
                    cx.notify();
                }
                return true;
            }
            k if plain => {
                let Some(i) = review.navigate(k) else {
                    return true;
                };
                Action::Focus(i)
            }
            _ => return true,
        };
        self.replacement_action(action, window, cx);
        true
    }
}

#[cfg(test)]
mod tests;
