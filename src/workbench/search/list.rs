//! The results of the Search view: which ones are open, chosen or dismissed,
//! and how they react to clicks, keys and changes in the files.
use super::{
    history::{Field, History},
    marks::Marks,
    results::{Collapse, Item, Key, Options, Order, Results},
    *,
};
use crate::workspace::search::{
    MAX_MATCHES, Rules, SourceLine,
    cells::{Filters, Spot},
};
use gpui::{App, AsyncApp, WeakEntity};
use std::{collections::HashMap, ops::Range, sync::Arc};

/// The tab that shows a file as it would be after all replacements.
const PREVIEW: &str = "search-preview:";
const PAGE: usize = 12;

pub(in crate::workbench) struct List {
    pub results: Results,
    pub focus: FocusHandle,
    pub scroll: UniformListScrollHandle,
    pub history: History,
    /// The view that a button chose instead of the one in the settings.
    pub tree: Option<bool>,
    /// How the last search in a Search Editor was set up.
    pub prior: Option<search_editor::Prior>,
    /// What the matches answer.
    pub asked: Option<Query>,
    /// Matches that the user removed, with their lines.
    dismissed: HashMap<Key, String>,
    /// Files that changed after the search, with the number of the change.
    changed: BTreeMap<PathBuf, u64>,
    changes: u64,
    /// Where to go after a replacement.
    next: Option<Next>,
    /// A file to select once the matches are there.
    pub(super) wanted: Option<PathBuf>,
    opening: Option<Task<()>>,
    updating: Option<Task<()>>,
    replacing: Option<Task<()>>,
    remembering: Option<Task<()>>,
    /// The search takes long enough to offer to stop it.
    pub slow: bool,
    waiting: Option<Task<()>>,
    pub marks: Marks,
    /// The open notebooks as they were read last.
    pub books: HashMap<PathBuf, notebook::Reading>,
    /// A notebook opens, and then its match comes that was chosen.
    going: Option<Going>,
    /// Where to look in notebooks.
    pub cells: Filters,
    pub closed: closed::Shelf,
    /// Shown while nothing is found: what a replacement did.
    pub notice: Option<String>,
    /// Files are being changed. Another search waits for the end of it.
    pub writing: bool,
    pub postponed: bool,
    #[cfg(feature = "smoke")]
    pub bounds: Vec<gpui::Bounds<gpui::Pixels>>,
}

/// The way to a match in the file of a notebook, whose cells nobody has
/// searched yet.
struct Going {
    path: PathBuf,
    /// Where it is, if it was found in a cell.
    spot: Spot,
    /// Its number among the matches of the file.
    index: usize,
    focus: bool,
}

enum Next {
    Row(Key),
    Match {
        path: PathBuf,
        /// Its number in the file with and without the replaced matches.
        before: usize,
        after: usize,
        remaining: usize,
        open: bool,
    },
}

/// How a match opens.
#[derive(Clone, Copy, Default)]
pub(in crate::workbench) struct Opening {
    pub focus: bool,
    pub keep: bool,
    pub side: bool,
}

struct Update {
    paths: Vec<(PathBuf, u64)>,
    query: Query,
    buffers: Buffers,
    settings: settings::Settings,
    generation: u64,
}

fn uri(path: &Path) -> Option<url::Url> {
    match crate::remote::uri(path) {
        Some(uri) => url::Url::parse(&uri).ok(),
        None => url::Url::from_file_path(path).ok(),
    }
}

fn preview_uri(path: &Path) -> String {
    let url = uri(path);
    let path = url.as_ref().map_or("", |url| url.path());
    format!("{PREVIEW}{path}")
}

/// Where a match begins once the earlier ones in its file are replaced.
fn proposed_line(group: &[Match], index: usize) -> usize {
    let line = group[index].start.line;
    let removed: usize = (group[..index].iter())
        .map(|hit| hit.end.line - hit.start.line)
        .sum();
    let added: usize = group[..index].iter().map(|hit| hit.replacement_lines).sum();
    line - removed + added
}

/// The matches of the file with this one.
fn file_of(matches: &[Match], ix: usize) -> Range<usize> {
    let path = &matches[ix].path;
    let first = matches[..ix].iter().rposition(|hit| hit.path != *path);
    let end = matches[ix..].iter().position(|hit| hit.path != *path);
    first.map_or(0, |first| first + 1)..end.map_or(matches.len(), |end| ix + end)
}

/// Where the matches of a file went when it changed. Those before and after
/// the change keep their lines.
fn follow(old: &[&str], new: &[Match]) -> Vec<Option<usize>> {
    let most = old.len().min(new.len());
    if old.len() == new.len() {
        return (0..most).map(Some).collect();
    }
    let same = |a: usize, b: usize| old[a] == new[b].text;
    let head = (0..most).take_while(|ix| same(*ix, *ix)).count();
    let last = |ix: usize| same(old.len() - 1 - ix, new.len() - 1 - ix);
    let tail = (0..most - head).take_while(|ix| last(*ix)).count();
    let place = |ix: usize| {
        let after = old.len() - ix;
        match ix {
            _ if ix < head => Some(ix),
            _ if after <= tail => Some(new.len() - after),
            _ => None,
        }
    };
    (0..old.len()).map(place).collect()
}

impl List {
    pub fn new(cx: &mut Context<Workbench>) -> Self {
        Self {
            results: Default::default(),
            focus: cx.focus_handle().tab_stop(true),
            scroll: UniformListScrollHandle::new(),
            history: Default::default(),
            tree: None,
            prior: None,
            asked: None,
            dismissed: Default::default(),
            changed: Default::default(),
            changes: 0,
            next: None,
            wanted: None,
            opening: None,
            updating: None,
            replacing: None,
            remembering: None,
            slow: false,
            waiting: None,
            marks: Default::default(),
            books: Default::default(),
            going: None,
            cells: Default::default(),
            closed: Default::default(),
            notice: None,
            writing: false,
            postponed: false,
            #[cfg(feature = "smoke")]
            bounds: vec![],
        }
    }

    /// Rows that a new search says nothing about go away.
    pub fn clear(&mut self) {
        self.results.reset();
        self.dismissed.clear();
        self.asked = None;
        self.marks.point_away();
        self.notice = None;
        self.scroll = UniformListScrollHandle::new();
        self.stop();
    }

    fn stop(&mut self) {
        self.changed.clear();
        self.next = None;
        self.opening = None;
        self.going = None;
        self.updating = None;
        self.replacing = None;
    }

    fn note(&mut self, path: PathBuf) {
        self.changes += 1;
        self.changed.insert(path, self.changes);
    }

    /// Matches that were found again in changed files. The dismissed ones
    /// among them stay away, and the selection moves along.
    fn adopt(&mut self, paths: &[PathBuf], hits: Vec<Match>, shown: &[Match]) -> Vec<Match> {
        let mut stay = vec![];
        let mut moved = HashMap::new();
        let mut files: HashMap<PathBuf, Vec<Match>> = HashMap::new();
        for hit in hits {
            files.entry(hit.path.clone()).or_default().push(hit);
        }
        for path in paths {
            let new = files.remove(path).unwrap_or_default();
            let mut old: Vec<_> = (shown.iter())
                .filter(|hit| hit.path == *path)
                .map(|hit| (hit.spot(), hit.text.clone(), false))
                .collect();
            self.dismissed.retain(|key, text| match key {
                &Key::Hit(ref file, spot) if file == path => {
                    old.push((spot, std::mem::take(text), true));
                    false
                }
                _ => true,
            });
            old.sort_by_key(|(spot, ..)| *spot);
            let lines: Vec<_> = old.iter().map(|(_, text, _)| text.as_str()).collect();
            let places = follow(&lines, &new);
            let mut gone = vec![false; new.len()];
            for ((spot, _, dismissed), place) in old.iter().zip(places) {
                let Some(place) = place else { continue };
                gone[place] = *dismissed;
                if !dismissed {
                    let key = Key::Hit(path.clone(), *spot);
                    moved.insert(key, Key::hit(&new[place]));
                }
            }
            for (hit, gone) in new.into_iter().zip(gone) {
                if gone {
                    self.dismissed.insert(Key::hit(&hit), hit.text);
                } else {
                    stay.push(hit);
                }
            }
        }
        self.results.rename(&moved);
        stay
    }

    pub fn restore_dismissed(&mut self) {
        self.dismissed.clear();
    }

    /// Prepare for a query. Tells whether it finds the same matches again.
    pub fn ask(&mut self, query: &Query) -> bool {
        let plain = |query: &Query| Query {
            replace: None,
            preserve_case: false,
            ..query.clone()
        };
        let same = (self.asked.as_ref()).is_some_and(|asked| plain(asked) == plain(query));
        if same {
            self.stop();
        } else {
            self.clear();
        }
        self.asked = (!query.term.is_empty()).then(|| query.clone());
        same
    }

    pub fn everything_dismissed(&self) -> bool {
        !self.dismissed.is_empty()
    }

    fn reveal(&self, row: usize) {
        self.scroll.scroll_to_item(row, ScrollStrategy::Nearest);
    }
}

impl Workbench {
    /// A Search Editor lists files in the same order as the view.
    pub(in crate::workbench) fn sort_for_editor(&self, found: &mut search::Results) {
        let order = self.search_options().order;
        let firsts = |hits: &[Match]| {
            let mut first = 0;
            let groups = hits.chunk_by(|a, b| a.path == b.path).map(|group| {
                first += group.len();
                (group[0].path.clone(), first - group.len())
            });
            groups.collect::<Vec<_>>()
        };
        let before: HashMap<_, _> = firsts(&found.hits).into_iter().collect();
        let mut results = Results::default();
        results.options.order = order;
        results.modified = std::mem::take(&mut found.modified);
        results.arrange(&mut found.hits, &self.workspace.project);
        let Some(lines) = found.lines.take() else {
            return;
        };
        let mut files: HashMap<usize, Vec<SourceLine>> = HashMap::new();
        for line in lines {
            files.entry(line.file).or_default().push(line);
        }
        let mut sorted = vec![];
        for (path, file) in firsts(&found.hits) {
            let lines = before.get(&path).and_then(|first| files.remove(first));
            let lines = lines.into_iter().flatten();
            sorted.extend(lines.map(|line| SourceLine { file, ..line }));
        }
        found.lines = Some(sorted);
    }

    pub(in crate::workbench) fn search_rules(&self) -> Rules {
        const LIMIT: &str = "search.maxResults";
        let limit = self.settings.chosen(LIMIT);
        Rules {
            smart_case: self.settings.get("search.smartCase", "") == true,
            limit: match limit {
                Some(Value::Null) => 1_000_000,
                Some(limit) => limit.as_u64().map_or(MAX_MATCHES, |limit| limit as usize),
                None => MAX_MATCHES,
            },
            threads: (self.settings.get("search.ripgrep.maxThreads", "").as_u64())
                .map_or(0, |threads| threads as usize),
            modified: self.search_options().order == Order::Modified,
        }
    }

    fn search_options(&self) -> Options {
        let text = |key| self.settings.get(key, "").as_str().unwrap_or_default();
        Options {
            tree: (self.found.tree).unwrap_or_else(|| text("search.defaultViewMode") == "tree"),
            order: Order::parse(text("search.sortOrder")),
            collapse: Collapse::parse(text("search.collapseResults")),
        }
    }

    pub(in crate::workbench) fn search_as_tree(&self) -> bool {
        self.search_options().tree
    }

    /// Settings can change the matches or only their order.
    pub(in crate::workbench) fn apply_search_settings(&mut self, cx: &mut Context<Self>) {
        let rules = self.search_rules();
        if (self.found.asked.as_ref()).is_some_and(|asked| asked.rules != rules) {
            self.run_search(cx);
        } else if self.found.results.options != self.search_options() {
            self.arrange_search();
        }
    }

    pub(in crate::workbench) fn arrange_search(&mut self) {
        self.found.results.options = self.search_options();
        (self.found.results).arrange(&mut self.search.matches, &self.workspace.project);
        let groups = self.search.matches.chunk_by(|a, b| a.path == b.path);
        self.search.files = groups.count();
    }

    pub(super) fn search_started(&mut self, cx: &mut Context<Self>) {
        self.found.slow = false;
        self.found.waiting = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(2)).await;
            let _ = this.update(cx, |app, cx| {
                app.found.slow = app.search.searching;
                cx.notify();
            });
        }));
    }

    pub(super) fn search_finished(&mut self, cx: &mut Context<Self>) {
        let found = &mut self.found;
        if !found.dismissed.is_empty() {
            (self.search.matches).retain(|hit| !found.dismissed.contains_key(&Key::hit(hit)));
        }
        self.arrange_search();
        if let Some(path) = self.found.wanted.take()
            && let Some(ix) = self.search.matches.iter().position(|hit| hit.path == path)
        {
            self.choose_match(ix);
        }
        self.refresh_replace_previews(cx);
        // Texts that were only typed on the way to another are not kept.
        self.found.remembering = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(2)).await;
            let _ = this.update(cx, |app, cx| app.remember_search(cx));
        }));
        if !self.found.changed.is_empty() {
            self.update_matches(Duration::ZERO, cx);
        }
    }

    pub(in crate::workbench) fn remember_search(&mut self, cx: &App) {
        #[cfg(target_os = "macos")]
        if self.settings.get("search.globalFindClipboard", "") == true {
            let term = self.search.settings(cx).term;
            if !term.is_empty() {
                cx.write_to_find_pasteboard(gpui::ClipboardItem::new_string(term));
            }
        }
        let search = &self.search;
        let fields = [
            (Field::Query, &search.query, true),
            (Field::Replacement, &search.replacement, search.replacing),
            (Field::Include, &search.include, true),
            (Field::Exclude, &search.exclude, true),
        ];
        for (field, input, used) in fields {
            if used {
                self.found.history.add(field, &input.read(cx).value());
            }
        }
    }

    /// Whether the results have matches of this file.
    fn is_found(&self, path: &Path) -> bool {
        let name = path.as_os_str();
        let mut matches = self.search.matches.iter();
        matches.any(|hit| hit.path.as_os_str() == name)
    }

    /// An open file changed, or closed without its changes.
    pub(in crate::workbench) fn search_edited(&mut self, path: &Path, cx: &mut Context<Self>) {
        if self.is_found(path) {
            self.found.note(path.to_owned());
            if !self.search.searching {
                self.update_matches(Duration::from_millis(250), cx);
            }
        }
    }

    /// Files that changed while a review was open.
    pub(in crate::workbench) fn search_missed(&mut self, cx: &mut Context<Self>) {
        if !self.found.changed.is_empty() {
            self.update_matches(Duration::ZERO, cx);
        }
    }

    /// Matches in these files were just replaced.
    pub(super) fn search_replaced(
        &mut self,
        paths: Vec<PathBuf>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        paths.into_iter().for_each(|path| self.found.note(path));
        self.found.replacing = Some(cx.spawn_in(w, async move |this, cx| {
            Self::search_changed_files(&this, cx).await;
            let _ = this.update_here(cx, |app, w, cx| app.go_to_next_result(w, cx));
        }));
    }

    fn update_matches(&mut self, delay: Duration, cx: &mut Context<Self>) {
        self.found.updating = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(delay).await;
            Self::search_changed_files(&this, cx).await;
        }));
    }

    /// Search only the files that changed. The other results stay as they are.
    async fn search_changed_files(this: &WeakEntity<Self>, cx: &mut AsyncApp) {
        let Ok(Some(mut update)) = this.update(cx, |app, cx| app.changed_files(cx)) else {
            return;
        };
        let paths = update.paths.iter().map(|(path, _)| path.clone());
        let paths = Some(paths.collect());
        let (query, buffers) = (&update.query, &mut update.buffers);
        if Self::read_closed(this, query, paths, buffers, cx)
            .await
            .is_err()
        {
            return;
        }
        let guard = Arc::new(());
        let weak = Arc::downgrade(&guard);
        let found = cx
            .background_spawn(async move {
                let open = |path: &PathBuf| update.buffers.is_open(path);
                let paths = update.paths.iter().map(|(path, _)| path);
                let paths = paths.filter(|path| !update.query.only_open || open(path));
                let paths = paths.cloned().collect();
                let found = search::find_in(
                    &update.query,
                    paths,
                    &update.buffers,
                    |path| update.settings.default_encoding(Some(path)).encoding,
                    || weak.strong_count() == 0,
                );
                (update.paths, update.generation, found)
            })
            .await;
        drop(guard);
        let (paths, generation, found) = found;
        let _ = this.update(cx, |app, cx| {
            if app.search.generation != generation || app.search.applying {
                return app.update_matches(Duration::from_millis(250), cx);
            }
            // Rows of the last frame no longer stand for the same matches.
            app.search.generation += 1;
            let mut files = vec![];
            for (path, change) in paths {
                // It may have changed again in the meantime.
                if app.found.changed.get(&path) == Some(&change) {
                    app.found.changed.remove(&path);
                }
                files.push(path);
            }
            let found = found.unwrap_or_default();
            let hits = (app.found).adopt(&files, found.hits, &app.search.matches);
            app.search.matches.retain(|hit| !files.contains(&hit.path));
            app.search.matches.extend(hits);
            app.found.results.modified.extend(found.modified);
            app.arrange_search();
            app.refresh_replace_previews(cx);
            cx.notify();
        });
        let _ = this.update_here(cx, |app, w, cx| app.go_on_in_notebook(w, cx));
    }

    fn changed_files(&mut self, cx: &mut Context<Self>) -> Option<Update> {
        let search = &self.search;
        if search.searching || search.applying || search.review.is_some() {
            return None;
        }
        // Without a connection every file would seem to be gone.
        if self.authority().is_some() && self.distant.reach() != distant::Reach::Here {
            return None;
        }
        if self.found.changed.is_empty() {
            return None;
        }
        // This update is for them as well.
        for path in self.read_notebooks(cx) {
            if self.is_found(&path) {
                self.found.note(path);
            }
        }
        let query = self.found.asked.clone()?;
        let mut buffers = self.search_buffers(query.only_open, cx);
        let changed = &self.found.changed;
        let paths: Vec<_> = (changed.iter())
            .map(|(path, change)| (path.clone(), *change))
            .collect();
        buffers.retain_paths(|path| changed.contains_key(path));
        Some(Update {
            paths,
            query,
            buffers,
            settings: self.settings.clone(),
            generation: self.search.generation,
        })
    }

    /// The match of the row with the cursor, if it is one.
    pub(super) fn match_at_cursor(&self) -> Option<usize> {
        let at = self.found.results.at(&self.search.matches)?;
        let row = &self.found.results.rows()[at];
        (row.item == Item::Hit).then_some(row.hits.start)
    }

    pub(in crate::workbench) fn choose_row(&mut self, row: usize) {
        let results = &mut self.found.results;
        if let Some(key) = (results.rows().get(row)).and_then(|row| row.key(&self.search.matches)) {
            results.choose(key);
            self.found.reveal(row);
        }
    }

    /// Put the cursor on a match, wherever its file and folders are closed.
    fn choose_match(&mut self, ix: usize) {
        let matches = &self.search.matches;
        let key = Key::hit(&matches[ix]);
        let results = &mut self.found.results;
        if results.position(&key, matches).is_none() {
            results.expand(ix..ix + 1, matches);
        }
        if let Some(row) = results.position(&key, matches) {
            self.choose_row(row);
        }
    }

    pub(in crate::workbench) fn open_match(
        &mut self,
        ix: usize,
        how: Opening,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(hit) = self.search.matches.get(ix).cloned() else {
            return;
        };
        self.found.opening = None;
        self.found.going = None;
        self.found.marks.point_away();
        self.remember_search(cx);
        let replaces = hit.cell.is_none()
            && hit.replacement.is_some()
            && !self.search.replacement.read(cx).value().is_empty()
            && self.settings.get("search.useReplacePreview", "") != false;
        if replaces {
            return self.preview_replacement(ix, how, w, cx);
        }
        let placement = host::Placement {
            preview: Some(!how.keep),
            preserve_focus: !how.focus,
            column: how.side.then_some(-2),
            ..Default::default()
        };
        self.show_match(hit, placement, w, cx);
    }

    pub(super) fn show_match(
        &mut self,
        hit: Match,
        placement: host::Placement,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let path = hit.path.clone();
        if self.is_away(&path) {
            self.loads_for(&path, &placement, w, cx, |app, placement, w, cx| {
                app.show_match(hit, placement, w, cx);
            });
            return;
        }
        let focus = !placement.preserve_focus;
        let in_book = hit.cell.is_some() || self.is_notebook_file(&path).is_some();
        let at = (!in_book).then_some(hit.start);
        let Some(tab) = self.open_file_as(&path, at, in_book, placement, w, cx) else {
            return;
        };
        let doc = self.tabs.get(tab).and_then(Tab::doc);
        if in_book && doc.is_none() {
            let goal = hit.goal();
            if !goal.is_some_and(|goal| self.go_in_notebook(tab, &goal, focus, w, cx)) {
                self.go_later(&hit, focus, cx);
            }
            return;
        }
        if doc.is_none_or(|doc| hit.matches_text(&doc.text)) {
            self.set_selection(tab, hit.start, hit.end, cx);
            if let Some(doc) = self.tabs.get(tab).and_then(Tab::doc)
                && !focus
            {
                let lines = hit.start.line..hit.end.line + 1;
                let editor = doc.editor.entity_id();
                (self.found.marks).point_at(editor, doc.version, lines);
            }
        } else {
            // The file on the disk is newer than the results.
            self.search_edited(&hit.path, cx);
        }
    }

    /// Go to a match in a notebook when its cells have been searched.
    fn go_later(&mut self, hit: &Match, focus: bool, cx: &mut Context<Self>) {
        let mut file = self
            .search
            .matches
            .iter()
            .filter(|other| other.path == hit.path);
        let Some(index) = file.position(|other| other.spot() == hit.spot()) else {
            return;
        };
        self.found.going = Some(Going {
            path: hit.path.clone(),
            spot: hit.spot(),
            index,
            focus,
        });
        self.search_edited(&hit.path, cx);
    }

    /// Go to the match in the same place. A file has other places, there the
    /// number of the match counts.
    fn go_on_in_notebook(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(going) = &self.found.going else {
            return;
        };
        let matches = self.search.matches.iter().enumerate();
        let is_open = |hit: &Match| hit.cell.as_ref().is_some_and(|cell| cell.open.is_some());
        let file = matches.filter(|(_, hit)| hit.path == going.path && is_open(hit));
        let file: Vec<_> = file.map(|(ix, _)| ix).collect();
        let same = |ix: &&usize| self.search.matches[**ix].spot() == going.spot;
        let same = file.iter().find(same).or(file.get(going.index));
        let Some(&ix) = same.or(file.last()) else {
            return;
        };
        let (tab, focus) = (self.notebook_index(&going.path), going.focus);
        self.found.going = None;
        let goal = self.search.matches[ix].goal();
        self.choose_match(ix);
        if let Some((tab, goal)) = tab.zip(goal) {
            self.go_in_notebook(tab, &goal, focus && self.is_active(tab), w, cx);
        }
    }

    fn open_match_soon(&mut self, w: &Window, cx: &mut Context<Self>) {
        self.found.opening = Some(cx.spawn_in(w, async move |this, cx| {
            // Holding an arrow key passes over many matches.
            cx.background_executor()
                .timer(Duration::from_millis(75))
                .await;
            let _ = this.update_here(cx, |app, w, cx| {
                if app.found.focus.is_focused(w)
                    && let Some(ix) = app.match_at_cursor()
                {
                    app.open_match(ix, Opening::default(), w, cx);
                }
            });
        }));
    }

    fn preview_replacement(
        &mut self,
        ix: usize,
        how: Opening,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let file = file_of(&self.search.matches, ix);
        let group = self.search.matches[file.clone()].to_vec();
        let current = ix - file.start;
        let path = group[0].path.clone();
        let sources = replacement::Sources::capture(self, &group);
        let rules = self.diff_rules(&path);
        let generation = self.search.generation;
        self.found.opening = Some(cx.spawn_in(w, async move |this, cx| {
            let prepared = cx
                .background_spawn(async move {
                    let group = sources.settle(group)?;
                    let line = proposed_line(&group, current);
                    anyhow::Ok((Self::prepare_replacement(&group, &sources, rules)?, line))
                })
                .await;
            let _ = this.update_here(cx, |app, w, cx| {
                if app.search.generation != generation {
                    return;
                }
                let (prepared, line) = match prepared {
                    Ok(prepared) => prepared,
                    Err(error) => {
                        app.message("warn", error.to_string(), cx);
                        return app.search_edited(&path, cx);
                    }
                };
                let placement = host::Placement {
                    preview: Some(!how.keep),
                    preserve_focus: !how.focus,
                    column: how.side.then_some(-2),
                    ..Default::default()
                };
                let tab = app.show_diff(Self::replaced_file(&path, prepared), placement, w, cx);
                if let Some(Tab::Diff(diff, _)) = app.tabs.get(tab) {
                    let pos = Pos { line, character: 0 };
                    diff.reveal(pos, pos, 1);
                }
            });
        }));
    }

    fn prepare_replacement(
        group: &[Match],
        sources: &replacement::Sources,
        rules: diff::Rules,
    ) -> anyhow::Result<diff::Prepared> {
        sources.verify()?;
        let file = search::preview(group, &sources.buffers)?;
        let before = file.before.to_string();
        Ok(diff::Prepared::with(before, file.after, rules))
    }

    fn replaced_file(path: &Path, prepared: diff::Prepared) -> diff::DiffEditor {
        let original = uri(path).map_or_else(String::new, String::from);
        diff::DiffEditor::new(
            format!("{0} ↔ {0} (Replace Preview)", name(path)),
            original,
            preview_uri(path),
            prepared,
        )
    }

    /// Open previews follow the replacement text and the file.
    fn refresh_replace_previews(&mut self, cx: &mut Context<Self>) {
        let shown: Vec<String> = (self.tabs.iter())
            .filter_map(|tab| match tab {
                Tab::Diff(diff, _) if diff.modified.starts_with(PREVIEW) => {
                    Some(diff.modified.clone())
                }
                _ => None,
            })
            .collect();
        if shown.is_empty() || !self.search.replacing {
            return;
        }
        let groups = self.search.matches.chunk_by(|a, b| a.path == b.path);
        let groups: Vec<_> = groups
            .filter(|group| shown.contains(&preview_uri(&group[0].path)))
            .map(|group| {
                let sources = replacement::Sources::capture(self, group);
                (group.to_vec(), sources, self.diff_rules(&group[0].path))
            })
            .collect();
        let generation = self.search.generation;
        cx.spawn(async move |this, cx| {
            let ready = cx
                .background_spawn(async move {
                    let mut ready = vec![];
                    for (group, sources, rules) in groups {
                        let Ok(group) = sources.settle(group) else {
                            continue;
                        };
                        if let Ok(prepared) = Self::prepare_replacement(&group, &sources, rules) {
                            ready.push((group[0].path.clone(), prepared));
                        }
                    }
                    ready
                })
                .await;
            let _ = this.update_here(cx, |app, w, cx| {
                if app.search.generation != generation {
                    return;
                }
                app.close_replace_previews(w, cx);
                for (path, prepared) in ready {
                    let uri = preview_uri(&path);
                    app.version += 1;
                    let version = app.version;
                    for tab in &mut app.tabs {
                        if let Tab::Diff(diff, _) = tab
                            && diff.modified == uri
                        {
                            let mut next = Self::replaced_file(&path, prepared);
                            next.version = version;
                            **diff = next;
                            break;
                        }
                    }
                }
                app.sync_tabs();
                cx.notify();
            });
        })
        .detach();
    }

    /// A preview closes when its file has no matches any more.
    fn close_replace_previews(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let preview =
            |tab: &Tab| matches!(tab, Tab::Diff(diff, _) if diff.modified.starts_with(PREVIEW));
        if !self.tabs.iter().any(preview) {
            return;
        }
        let groups = self.search.matches.chunk_by(|a, b| a.path == b.path);
        let current: Vec<_> = groups.map(|group| preview_uri(&group[0].path)).collect();
        let here = self.found.focus.is_focused(w) || self.search.focused(w, cx);
        let focus = w.focused(cx).filter(|_| here);
        for ix in (0..self.tabs.len()).rev() {
            if let Tab::Diff(diff, _) = &self.tabs[ix]
                && diff.modified.starts_with(PREVIEW)
                && !current.contains(&diff.modified)
            {
                self.remove(ix, w, cx);
            }
        }
        if let Some(focus) = focus {
            w.focus(&focus, cx);
        }
    }

    /// The matches that a command is about.
    fn chosen_matches(&self) -> Vec<Range<usize>> {
        let rows = self.found.results.targets(&self.search.matches);
        rows.iter().map(|row| row.hits.clone()).collect()
    }

    fn search_ready(&self) -> bool {
        !self.search.searching && !self.search.applying && self.search.review.is_none()
    }

    pub(super) fn dismiss_results(&mut self, cx: &mut Context<Self>) {
        let gone = self.chosen_matches();
        if gone.is_empty() || !self.search_ready() {
            return;
        }
        let matches = &mut self.search.matches;
        let next = self.found.results.after(&gone, matches);
        for range in gone.into_iter().rev() {
            let hits = matches.drain(range);
            let hits = hits.map(|hit| (Key::hit(&hit), hit.text));
            self.found.dismissed.extend(hits);
        }
        self.search.generation += 1;
        match next {
            Some(key) => self.found.results.choose(key),
            None => self.found.results.forget(),
        }
        self.arrange_search();
        if let Some(row) = self.found.results.at(&self.search.matches) {
            self.found.reveal(row);
        }
        self.refresh_replace_previews(cx);
        cx.notify();
    }

    pub(super) fn replace_results(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let gone = self.chosen_matches();
        if gone.is_empty() || !self.search.replacing || !self.search_ready() {
            return;
        }
        let matches = &self.search.matches;
        let single = self.match_at_cursor().is_some() && gone.len() == 1;
        let next = self.found.results.after(&gone, matches).map(|key| {
            let hit = matches.iter().position(|hit| Key::hit(hit) == key);
            let Some(ix) = hit.filter(|_| matches!(key, Key::Hit(..))) else {
                return Next::Row(key);
            };
            let file = file_of(matches, ix);
            let stays = |ix: &usize| !gone.iter().any(|range| range.contains(ix));
            Next::Match {
                path: matches[ix].path.clone(),
                before: ix - file.start,
                after: (file.start..ix).filter(stays).count(),
                remaining: file.filter(stays).count(),
                open: single,
            }
        });
        let hits = gone.into_iter().flat_map(|range| matches[range].to_vec());
        let hits: Vec<_> = hits.collect();
        self.apply_replacements(hits, w, cx);
        if self.search.applying {
            self.found.next = next;
        }
    }

    /// After some matches were replaced, go on with the one behind them.
    pub(super) fn go_to_next_result(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let next = self.found.next.take();
        self.close_replace_previews(w, cx);
        let matches = &self.search.matches;
        if matches.is_empty() {
            return self.found.results.forget();
        }
        match next {
            Some(Next::Row(key)) => {
                if let Some(row) = self.found.results.position(&key, matches) {
                    self.choose_row(row);
                }
            }
            Some(Next::Match {
                path,
                before,
                after,
                remaining,
                open,
            }) => {
                let Some(first) = matches.iter().position(|hit| hit.path == path) else {
                    return;
                };
                let file = file_of(matches, first);
                // Text that contains what it replaces is found again.
                let again = file.len() > remaining;
                let ix = first + if again { before } else { after };
                let ix = ix.min(file.end - 1);
                self.choose_match(ix);
                if open {
                    self.open_match(ix, Opening::default(), w, cx);
                }
            }
            None => {}
        }
        cx.notify();
    }

    /// Go to a match from anywhere, with the keyboard in the editor after it.
    pub(super) fn step_result(&mut self, back: bool, w: &mut Window, cx: &mut Context<Self>) {
        if self.search.searching {
            return;
        }
        let Some(ix) = self.found.results.step(back, &self.search.matches) else {
            return;
        };
        if !self.side_visible(Sidebar::Search) {
            self.show_side(Sidebar::Search, w, cx);
        }
        self.choose_match(ix);
        let how = Opening {
            focus: true,
            ..Default::default()
        };
        self.open_match(ix, how, w, cx);
        cx.notify();
    }

    pub(super) fn focus_results(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.found.results.rows().is_empty() {
            return;
        }
        if self.found.results.at(&self.search.matches).is_none() {
            self.choose_row(0);
        }
        w.focus(&self.found.focus, cx);
        cx.notify();
    }

    pub(super) fn open_result(&mut self, side: bool, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(ix) = self.match_at_cursor() {
            let how = Opening {
                focus: true,
                keep: true,
                side,
            };
            return self.open_match(ix, how, w, cx);
        }
        if let Some(row) = self.found.results.at(&self.search.matches) {
            self.toggle_row(row);
            cx.notify();
        }
    }

    pub(in crate::workbench) fn toggle_row(&mut self, row: usize) {
        let results = &mut self.found.results;
        if let Some(open) = results.rows().get(row).map(|row| row.open) {
            results.set_open(row, !open, &self.search.matches);
        }
    }

    pub(in crate::workbench) fn search_row_clicked(
        &mut self,
        row: usize,
        event: &gpui::ClickEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.takes_pinned(list_commands::List::Search, row, event, w, cx) {
            return;
        }
        let mods = event.modifiers();
        let (adds, side) = (self.click_adds(mods, cx), self.click_goes_beside(mods, cx));
        let matches = &self.search.matches;
        let results = &mut self.found.results;
        let Some(clicked) = results.rows().get(row).cloned() else {
            return;
        };
        let Some(key) = clicked.key(matches) else {
            return;
        };
        w.focus(&self.found.focus, cx);
        cx.notify();
        if adds {
            return results.also(key);
        }
        if mods.shift {
            return results.up_to(row, matches);
        }
        results.choose(key);
        if clicked.item != Item::Hit {
            if self.click_expands(event) {
                match self.click_takes_all(event, cx) {
                    true => {
                        let matches = &self.search.matches;
                        self.found.results.turn_all(row, matches);
                    }
                    false => self.toggle_row(row),
                }
            }
            return;
        }
        if !self.click_opens(event) {
            return;
        }
        let twice = event.click_count() > 1;
        let how = Opening {
            focus: twice,
            keep: view::clicks::keeps(event),
            side,
        };
        self.open_match(clicked.hits.start, how, w, cx);
    }

    /// A menu or a button is about the row under the pointer, or about all
    /// chosen rows if it is one of them.
    pub(in crate::workbench) fn point_at_row(&mut self, row: usize) {
        let matches = &self.search.matches;
        let results = &mut self.found.results;
        let key = results.rows().get(row).and_then(|row| row.key(matches));
        match key {
            Some(key) if results.is_chosen(&key) => results.cursor = Some(key),
            Some(key) => results.choose(key),
            None => {}
        }
    }

    pub(in crate::workbench) fn search_key(
        &mut self,
        event: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.picker.is_some()
            || self.search.review.is_some()
            || !self.side_visible(Sidebar::Search)
        {
            return false;
        }
        let key = event.keystroke.key.as_str();
        let mods = event.keystroke.modifiers;
        if !self.found.focus.is_focused(w) {
            return false;
        }
        let matches = &self.search.matches;
        let results = &mut self.found.results;
        let last = results.rows().len().checked_sub(1);
        let Some(last) = last else {
            return false;
        };
        let current = results.at(matches);
        let at = current.unwrap_or(0);
        let secondary = mods == gpui::Modifiers::secondary_key(cx);
        let next = match key {
            "a" if secondary => {
                results.choose_all(matches);
                return true;
            }
            "enter" if mods == Default::default() => {
                self.open_result(false, w, cx);
                return true;
            }
            "enter" if mods == gpui::Modifiers::control() => {
                self.open_result(true, w, cx);
                return true;
            }
            "down" if secondary && cfg!(target_os = "macos") => {
                self.open_result(false, w, cx);
                return true;
            }
            _ if mods.control || mods.alt || mods.platform || mods.function => return false,
            "escape" => {
                if results.many() {
                    let key = results.rows()[at].key(matches);
                    key.into_iter().for_each(|key| results.choose(key));
                } else if self.search.searching {
                    self.cancel_sidebar_search(cx);
                } else {
                    w.focus(&self.search.query.focus_handle(cx), cx);
                }
                return true;
            }
            "space" => {
                match self.match_at_cursor() {
                    Some(ix) => self.open_match(ix, Opening::default(), w, cx),
                    None if current.is_some() => self.toggle_row(at),
                    None => {}
                }
                return true;
            }
            "left" => {
                let row = &results.rows()[at];
                if row.open {
                    self.toggle_row(at);
                    return true;
                }
                let depth = row.depth;
                let above = results.rows()[..at].iter();
                above
                    .rev()
                    .position(|row| row.depth < depth)
                    .map_or(at, |up| at - 1 - up)
            }
            "right" => {
                let row = &results.rows()[at];
                if !row.open && row.item != Item::Hit {
                    self.toggle_row(at);
                    return true;
                }
                if row.open { at + 1 } else { at }
            }
            "home" => 0,
            "end" => last,
            "up" => at.saturating_sub(1),
            "down" if current.is_none() => 0,
            "down" => at + 1,
            "pageup" => at.saturating_sub(PAGE),
            "pagedown" => at + PAGE,
            _ => return false,
        };
        let next = next.min(last);
        if mods.shift {
            self.found.results.up_to(next, &self.search.matches);
            self.found.reveal(next);
        } else {
            self.choose_row(next);
            self.open_match_soon(w, cx);
        }
        true
    }

    /// Put a text from the history into the field with the keyboard.
    pub(in crate::workbench) fn older_text(
        &mut self,
        back: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let search = &self.search;
        let fields = [
            (Field::Query, &search.query),
            (Field::Replacement, &search.replacement),
            (Field::Include, &search.include),
            (Field::Exclude, &search.exclude),
        ];
        let focused =
            |(_, input): &(Field, &Entity<InputState>)| input.focus_handle(cx).is_focused(w);
        let Some((field, input)) = fields.into_iter().find(focused) else {
            return;
        };
        let shown = input.read(cx).value().to_string();
        let Some(text) = self.found.history.step(field, &shown, back) else {
            return;
        };
        input.clone().update(cx, |input, cx| {
            input.set_value(text, w, cx);
            input.select_all(w, cx);
        });
        if field == Field::Query {
            self.search.escaped = false;
        }
        self.search_typed(cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn matches_keep_their_place_around_a_change() {
        let hits = |text: &str| {
            let dir = tempfile::tempdir().unwrap();
            fs::write(dir.path().join("a"), text).unwrap();
            let query = Query {
                term: "x".into(),
                ..Default::default()
            };
            let found = search::find(dir.path(), &query, &Buffers::new(), || false);
            found.unwrap().hits
        };
        let old = hits("x1\nx2\nx3\nx4");
        let old: Vec<_> = old.iter().map(|hit| hit.text.as_str()).collect();
        let places = |text: &str| follow(&old, &hits(text));
        let all = [Some(0), Some(1), Some(2), Some(3)];
        assert_eq!(places("\nx1\n\nx2\nx3\nx4"), all);
        assert_eq!(places("x1\nx2 changed\nx3\nx4"), all);
        assert_eq!(places("x1\nx3\nx4"), [Some(0), None, Some(1), Some(2)]);
        assert_eq!(
            places("x0\nx1\nx2\nx3\nx4"),
            all.map(|ix| ix.map(|ix| ix + 1))
        );
        assert_eq!(places("y"), [None; 4]);
        let two = places("x1\nx1\nx2\nx3\nx4");
        assert_eq!(two, [Some(0), Some(2), Some(3), Some(4)]);
    }

    #[test]
    fn previews_scroll_to_the_line_after_earlier_replacements() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("a"), "x\ny x\ny x\ny").unwrap();
        fs::write(dir.path().join("b"), "x").unwrap();
        let query = Query {
            term: r"x\ny|x".into(),
            regex: true,
            replace: Some("1\n2\n3".into()),
            ..Default::default()
        };
        let found = search::find(dir.path(), &query, &Buffers::new(), || false);
        let hits = found.unwrap().hits;
        assert_eq!(hits.len(), 4);
        let lines = [0, 1, 2].map(|ix| proposed_line(&hits[..3], ix));
        // Each match takes away one line break and adds two.
        assert_eq!(lines, [0, 2, 4]);
        assert_eq!(file_of(&hits, 1), 0..3);
        assert_eq!(file_of(&hits, 3), 3..4);
        assert!(preview_uri(&hits[0].path).starts_with("search-preview:/"));
        assert_ne!(preview_uri(&hits[0].path), preview_uri(&hits[3].path));
    }
}
