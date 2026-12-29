//! Files by name. The ones that were open come first.
use super::*;
use crate::{remote, terminal::Target};
use history::Visit;
use std::{
    collections::HashSet,
    sync::{
        Arc, LazyLock,
        atomic::{AtomicBool, Ordering},
    },
};

/// More files are compared in the background.
const AT_ONCE: usize = 4_000;
const LIMIT: usize = 512;

/// A file of the workspace with the texts of its row.
#[derive(Clone, Debug)]
pub struct Known {
    pub path: PathBuf,
    title: String,
    detail: String,
}

impl Known {
    pub fn new(project: &workspace::Project, path: PathBuf) -> Self {
        let folder = path.parent().map(|folder| project.label(folder));
        Self {
            title: name(&path),
            detail: folder.unwrap_or_default(),
            path,
        }
    }

    /// The row above the matches in this file.
    pub fn header(self, list: &mut List) {
        list.add(Row::File(self.path), self.title, self.detail);
        list.last().header = true;
    }

    fn item(&self) -> fuzzy::Item<'_> {
        fuzzy::Item {
            title: &self.title,
            detail: &self.detail,
            path: self.path.to_str(),
        }
    }
}

type Found = Vec<(Known, fuzzy::Score)>;

fn choice(file: &Known, score: &fuzzy::Score) -> Choice {
    Choice {
        title: file.title.clone(),
        detail: file.detail.clone(),
        marks: score.title.clone(),
        detail_marks: score.detail.clone(),
        ..Default::default()
    }
}

/// Only files, for a list of its own. The indices are those of the files.
pub fn rows(files: &[Known], typed: &str) -> Vec<Choice> {
    let query = fuzzy::Query::new(typed);
    let found = match query.is_empty() {
        true => (0..files.len().min(200))
            .map(|ix| (ix, Default::default()))
            .collect(),
        false => fuzzy::best(files.iter().map(Known::item), &query, true, LIMIT, || false),
    };
    let rows = found.into_iter().map(|(index, score)| Choice {
        index,
        ..choice(&files[index], &score)
    });
    rows.collect()
}

/// A file or a symbol with what it takes to compare it with the others.
struct Hit {
    row: Row,
    choice: Choice,
    path: Option<String>,
    score: fuzzy::Score,
}

impl Hit {
    fn item(&self) -> fuzzy::Item<'_> {
        fuzzy::Item {
            title: &self.choice.title,
            detail: &self.choice.detail,
            path: self.path.as_deref(),
        }
    }
}

#[derive(Default)]
pub struct State {
    /// Results for a text. While they are missing, Enter has to wait.
    asked: Option<String>,
    found: Option<(String, Found)>,
    accept: Option<How>,
    task: Option<Task<()>>,
    stop: Option<Arc<AtomicBool>>,
    /// Symbols of the workspace that match the same text.
    pub symbols: Option<(u64, String, Vec<host::WorkspaceSymbol>)>,
    /// Why the names of another computer are missing.
    problem: Option<String>,
}

impl State {
    pub fn cancel(&mut self) {
        if let Some(stop) = self.stop.take() {
            stop.store(true, Ordering::Relaxed);
        }
        self.task = None;
        self.accept = None;
        self.asked = None;
    }
}

/// `name:12:3` and the other ways to write a place behind a name.
fn place(text: &str) -> (&str, Option<(Pos, Pos)>) {
    static PLACE: LazyLock<regex::Regex> = LazyLock::new(|| {
        let number = r"(?:line )?(\d*)(?:[#:,](\d*))?";
        let end = r"(?:-(\d*)(?:[#:,](\d*))?)?";
        regex::Regex::new(&format!(r"\s?[#:\(]{number}{end}\)?:?\s*$")).unwrap()
    });
    let Some(found) = PLACE.captures(text) else {
        return (text, None);
    };
    let at = found.get(0).unwrap().start();
    if at == 0 || text.starts_with('@') {
        return (text, None);
    }
    let number = |group| {
        let digits = found.get(group)?.as_str();
        digits.parse().ok().map(|n: usize| n.saturating_sub(1))
    };
    let start = Pos {
        line: number(1).unwrap_or(0),
        character: number(2).unwrap_or(0),
    };
    let end = number(3).map(|line| Pos {
        line,
        character: number(4).unwrap_or(0),
    });
    let end = end.filter(|end| (end.line, end.character) >= (start.line, start.character));
    (&text[..at], Some((start, end.unwrap_or(start))))
}

/// Files that a typed path means, although the search may leave them out.
fn typed_paths(text: &str, roots: &[PathBuf]) -> Vec<PathBuf> {
    let text = text.trim();
    if roots.iter().any(|root| remote::is(root)) {
        let files = roots
            .iter()
            .filter_map(|root| match Target::of_path(text, root) {
                Some(Target::File(path, _)) => Some(path),
                _ => None,
            });
        return files.collect();
    }
    let home = (text.strip_prefix('~'))
        .filter(|rest| rest.starts_with(['/', '\\']))
        .and_then(|rest| Some(std::env::home_dir()?.join(&rest[1..])));
    let typed = home.unwrap_or_else(|| PathBuf::from(text));
    let paths = match typed.is_absolute() {
        true => vec![typed],
        false => roots.iter().map(|root| root.join(&typed)).collect(),
    };
    let files = paths.into_iter().filter(|path| path.is_file());
    files
        .filter_map(|path| workspace::canonicalize(&path).ok())
        .collect()
}

fn compare(
    files: &[Known],
    listed: &HashSet<PathBuf>,
    query: &fuzzy::Query,
    stopped: impl Fn() -> bool,
) -> Found {
    let kept: Vec<_> = files.iter().filter(|f| !listed.contains(&f.path)).collect();
    let best = fuzzy::best(kept.iter().map(|f| f.item()), query, true, LIMIT, stopped);
    best.into_iter()
        .map(|(ix, score)| (kept[ix].clone(), score))
        .collect()
}

impl Workbench {
    pub(in crate::workbench) fn quick_open(
        &mut self,
        text: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.picker.is_none() {
            self.remember_focus(w, cx);
        }
        self.quick.files.cancel();
        self.quick.files.symbols = None;
        self.quick.help = false;
        self.pick_with_query(Picker::Files, text, w, cx);
        self.index_quick_files(cx);
    }

    pub(in crate::workbench) fn index_quick_files(&mut self, cx: &mut Context<Self>) {
        let root = self.workspace.project.clone();
        let revision = self.folder_changes.revision;
        let exclusions = self.workspace.excludes.clone();
        cx.spawn(async move |this, cx| {
            let mut names = distant::search::Names::default();
            if root.authority().is_some() || root.has_provided() {
                names = (Self::names_there(&this, false, cx).await).unwrap_or_else(|error| {
                    distant::search::Names {
                        note: Some(format!("{error:#}")),
                        ..Default::default()
                    }
                });
            }
            let problem = names.note.take();
            let index = cx.background_spawn(async move {
                let mut files = match root.authority() {
                    Some(_) => vec![],
                    None => workspace::list_files(&root, &exclusions),
                };
                files.append(&mut names.paths);
                let files = files.into_iter().map(|path| Known::new(&root, path));
                (files.collect::<Vec<_>>(), exclusions)
            });
            let (files, exclusions) = index.await;
            let _ = this.update(cx, |this, cx| {
                if this.folder_changes.revision != revision
                    || !this.workspace.excludes.same_snapshot(&exclusions)
                {
                    return;
                }
                this.quick.files.problem = problem;
                this.quick_files = Arc::new(files);
                this.quick.files.found = None;
                if matches!(this.picker, Some(Picker::Files | Picker::CompareFile(_))) {
                    this.filter(cx)
                }
            });
        })
        .detach();
    }

    /// Why files are missing in the lists.
    pub(in crate::workbench) fn quick_problem(&self) -> Option<&str> {
        self.quick.files.problem.as_deref()
    }

    /// The visits that can still be shown, with the texts of their rows.
    fn recent_items(&self) -> Vec<(Visit, Known)> {
        let project = &self.workspace.project;
        let hidden = |path: &Path| {
            project.folder(path).is_some_and(|folder| {
                let excludes = &self.workspace.excludes;
                excludes.hides(&folder.path, path)
            })
        };
        let known = |visit: &Visit| match visit {
            Visit::File(path) if hidden(path) => None,
            Visit::File(path) => Some(Known::new(project, path.clone())),
            Visit::Tab(id) => {
                let tab = self.tabs.iter().find(|tab| tab.tab_id() == *id)?;
                Some(Known {
                    path: PathBuf::new(),
                    title: tab.title().to_owned(),
                    detail: String::new(),
                })
            }
        };
        (self.quick.opened.iter())
            .filter_map(|visit| Some((visit.clone(), known(visit)?)))
            .collect()
    }

    pub(super) fn list_files(&mut self, text: &str, cx: &mut Context<Self>) {
        let mut list = List::default();
        if self.list_link(text, &mut list) {
            self.quick.files.cancel();
            return self.show_rows(list, cx);
        }
        let (typed, range) = place(text);
        self.quick.range = range;
        let query = fuzzy::Query::new(typed);
        if self.quick.help && text.is_empty() {
            self.help_rows("", &mut list, cx);
        }
        let start = list.rows.len();
        self.list_recent(&query, &mut list);
        list.group(start, "recently opened");
        let problem = self.quick.files.problem.clone();
        if let Some(problem) = &problem
            && self.authority().is_some()
        {
            self.quick.files.cancel();
            list.add(Row::Note, problem, "");
            return self.show_rows(list, cx);
        }
        let start = list.rows.len();
        if query.is_empty() {
            self.quick.files.cancel();
            if start == 0 {
                // A new workspace has nothing recent yet.
                for file in self.quick_files.iter().take(200) {
                    let row = Row::File(file.path.clone());
                    list.add(row, &file.title, &file.detail);
                }
            }
            return self.show_rows(list, cx);
        }
        self.ask_symbols(typed, cx);
        let Some(files) = self.matching_files(typed, &query, &list, cx) else {
            // Keep the old rows until the new ones are there.
            return;
        };
        let files = files.into_iter().map(|(file, score)| Hit {
            choice: choice(&file, &score),
            path: file.path.to_str().map(str::to_owned),
            row: Row::File(file.path),
            score,
        });
        let mut hits: Vec<_> = files.collect();
        let symbols = self.symbol_hits(typed, &query);
        if !symbols.is_empty() {
            hits.extend(symbols);
            hits.sort_by(|a, b| fuzzy::compare((a.item(), &a.score), (b.item(), &b.score), &query));
            hits.truncate(LIMIT);
        }
        for hit in hits {
            list.push(hit.row, hit.choice);
        }
        let label = match self.quick.files.symbols {
            Some(_) => "file and symbol results",
            None => "file results",
        };
        list.group(start, label);
        // Other folders and symbols can still have something.
        if let Some(problem) = &problem {
            list.add(Row::Note, problem, "");
        }
        self.show_rows(list, cx);
    }

    fn list_recent(&self, query: &fuzzy::Query, list: &mut List) {
        let searching = !query.is_empty();
        if searching && self.settings.get("search.quickOpen.includeHistory", "") == false {
            return;
        }
        let recent = self.recent_items();
        let mut order: Vec<_> = match searching {
            true => {
                let items = recent.iter().map(|(_, known)| known.item());
                fuzzy::best(items, query, true, usize::MAX, || false)
            }
            false => (0..recent.len())
                .map(|ix| (ix, Default::default()))
                .collect(),
        };
        let key = "search.quickOpen.history.filterSortOrder";
        if self.settings.get(key, "") == "recency" {
            order.sort_by_key(|(ix, _)| *ix);
        }
        for (ix, score) in order {
            let (visit, known) = &recent[ix];
            let row = match visit {
                Visit::File(path) => Row::File(path.clone()),
                Visit::Tab(id) => Row::Tab(id.clone()),
            };
            list.add(row, &known.title, &known.detail);
            let choice = list.last();
            choice.marks = score.title;
            choice.detail_marks = score.detail;
        }
    }

    /// The results for this text, or nothing until the background has them.
    fn matching_files(
        &mut self,
        typed: &str,
        query: &fuzzy::Query,
        list: &List,
        cx: &mut Context<Self>,
    ) -> Option<Found> {
        let listed: HashSet<_> = (list.rows.iter())
            .filter_map(|row| match row {
                Row::File(path) => Some(path.clone()),
                _ => None,
            })
            .collect();
        if let Some((text, found)) = &self.quick.files.found
            && text == typed
        {
            let new = |(file, _): &&(Known, fuzzy::Score)| !listed.contains(&file.path);
            return Some(found.iter().filter(new).cloned().collect());
        }
        if self.quick.files.asked.as_deref() == Some(typed) {
            return None;
        }
        self.quick.files.cancel();
        if self.quick_files.len() <= AT_ONCE && !query.has_separator() {
            return Some(compare(&self.quick_files, &listed, query, || false));
        }
        let stop = Arc::new(AtomicBool::new(false));
        self.quick.files.asked = Some(typed.to_owned());
        self.quick.files.stop = Some(stop.clone());
        let files = self.quick_files.clone();
        let project = self.workspace.project.clone();
        let (text, query) = (typed.to_owned(), query.clone());
        let work = cx.background_spawn(async move {
            let roots: Vec<_> = project.folders.iter().map(|f| f.path.clone()).collect();
            let mut found: Found = vec![];
            if query.has_separator() {
                for path in typed_paths(&text, &roots) {
                    found.push((Known::new(&project, path), Default::default()));
                }
            }
            let mut listed = listed;
            listed.extend(found.iter().map(|(file, _)| file.path.clone()));
            let stopped = || stop.load(Ordering::Relaxed);
            found.extend(compare(&files, &listed, &query, stopped));
            (text, found)
        });
        self.quick.files.task = Some(cx.spawn(async move |this, cx| {
            let found = work.await;
            let _ = this.update(cx, |app, cx| {
                if app.quick.files.asked.as_ref() != Some(&found.0) {
                    return;
                }
                let accept = app.quick.files.accept.take();
                app.quick.files.asked = None;
                app.quick.files.found = Some(found);
                app.filter(cx);
                if let Some(how) = accept {
                    app.accept_later(how, cx);
                }
            });
        }));
        None
    }

    /// Enter came before the results. Accept the first one when it is there.
    pub(super) fn wait_for_files(&mut self, how: How) -> bool {
        let waits = self.quick.files.asked.is_some();
        if waits {
            self.quick.files.accept = Some(how);
        }
        waits
    }

    fn list_link(&self, text: &str, list: &mut List) -> bool {
        let scheme = text.split_once("://").map(|(scheme, _)| scheme);
        let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '+' | '.' | '-');
        if !scheme.is_some_and(|scheme| scheme.len() > 1 && scheme.chars().all(plain)) {
            return false;
        }
        let local = url::Url::parse(text)
            .ok()
            .filter(|url| url.scheme() == "file");
        let local = local.and_then(|url| url.to_file_path().ok());
        let web = |url: &url::Url| matches!(url.scheme(), "http" | "https") && url.has_host();
        let link = url::Url::parse(text).ok().filter(web);
        match (link, local) {
            (Some(link), _) => list.add(Row::Link(link.into()), "Open Link", text),
            (_, Some(path)) => {
                let title = name(&path);
                list.add(Row::File(path), title, text);
            }
            _ => list.add(
                Row::Note,
                "Invalid Link",
                "Enter a valid web or file link to open it from Quick Open.",
            ),
        }
        true
    }

    /// `file@` goes on with the symbols of the selected file.
    pub(super) fn symbols_of_file(
        &mut self,
        text: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some((before, rest)) = text.split_once('@') else {
            return false;
        };
        // Only the character that was just typed counts. A name that is
        // pasted can have one as well.
        let typed = self.quick.shown.as_deref() == Some(before) && rest.is_empty();
        if self.quick_mode() != Some(Mode::Files) || before.is_empty() || !typed {
            return false;
        }
        let row = self.choices.get(self.selected);
        let Some(Row::File(path)) = row.and_then(|row| self.quick.rows.get(row.index)).cloned()
        else {
            return false;
        };
        if self.host.is_none() {
            return false;
        }
        if self.is_away(&path) {
            let (limit, text) = (self.most_bytes(&path), text.to_owned());
            self.loads_then(&path.clone(), limit, w, cx, move |app, w, cx| {
                // The user can have typed something else meanwhile.
                if app.quick_mode() == Some(Mode::Files)
                    && app.quick.shown.as_deref() == Some(&*text)
                {
                    app.ask_symbols_in(&path, &text, w, cx);
                }
            });
            return false;
        }
        self.ask_symbols_in(&path, text, w, cx)
    }

    fn ask_symbols_in(
        &mut self,
        path: &Path,
        text: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.show_unkept(path, w, cx) {
            return false;
        }
        let place = self.quick.preview.take();
        self.document_symbols(text, w, cx);
        self.quick.preview.put_back(place);
        self.quick.base = text.to_owned();
        true
    }

    fn ask_symbols(&mut self, typed: &str, cx: &mut Context<Self>) {
        let key = "search.quickOpen.includeSymbols";
        if self.host.is_none() || self.settings.get(key, "") != true {
            return;
        }
        if (self.quick.files.symbols.as_ref()).is_some_and(|(_, text, _)| text == typed) {
            return;
        }
        if let Some((old, _, _)) = self.quick.files.symbols.take() {
            self.send(json!({"type":"dismissWorkspaceSymbols", "session":old}));
        }
        self.symbol_session += 1;
        let session = self.symbol_session;
        self.quick.files.symbols = Some((session, typed.to_owned(), vec![]));
        let term = typed.to_owned();
        cx.spawn(async move |this, cx| {
            let delay = Duration::from_millis(200);
            cx.background_executor().timer(delay).await;
            let _ = this.update(cx, |app, _| {
                let current = app.quick.files.symbols.as_ref().map(|(id, _, _)| *id);
                if current == Some(session) {
                    app.send(json!({"type":"workspaceSymbols", "session":session, "query":term, "global":true}));
                }
            });
        })
        .detach();
    }

    /// Symbols that came for the text in Quick Open.
    pub(in crate::workbench) fn quick_symbols(
        &mut self,
        session: u64,
        items: Vec<host::WorkspaceSymbol>,
        cx: &mut Context<Self>,
    ) {
        if let Some((current, _, symbols)) = &mut self.quick.files.symbols
            && *current == session
        {
            *symbols = items;
            if matches!(self.picker, Some(Picker::Files)) {
                self.filter(cx);
            }
        }
    }

    /// Symbols for the same text, with how well files like them would fit.
    fn symbol_hits(&self, typed: &str, query: &fuzzy::Query) -> Vec<Hit> {
        let symbols = self.quick.files.symbols.as_ref();
        let Some((_, _, symbols)) = symbols.filter(|(_, text, _)| text == typed) else {
            return vec![];
        };
        let mut finder = symbols::sought::Finder::new(typed.trim());
        let mut scorer = fuzzy::Scorer::default();
        let hits = symbols.iter().map(|item| {
            let mut hit = Hit {
                row: Row::Symbol(item.clone()),
                choice: self.symbol_row(0, item, &mut finder),
                path: item.path.to_str().map(str::to_owned),
                score: Default::default(),
            };
            hit.score = scorer.score(hit.item(), query, true).unwrap_or_default();
            hit
        });
        hits.collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(line: usize, character: usize) -> Pos {
        Pos { line, character }
    }

    #[test]
    fn a_place_can_follow_the_name() {
        let same = |line, column| Some((at(line, column), at(line, column)));
        assert_eq!(place("main.rs"), ("main.rs", None));
        assert_eq!(place("main.rs:12"), ("main.rs", same(11, 0)));
        assert_eq!(place("main.rs:12:3"), ("main.rs", same(11, 2)));
        assert_eq!(place("main.rs(12,3)"), ("main.rs", same(11, 2)));
        assert_eq!(place("main.rs#12"), ("main.rs", same(11, 0)));
        assert_eq!(place("main.rs:"), ("main.rs", same(0, 0)));
        assert_eq!(place("main.rs (line 7)"), ("main.rs", same(6, 0)));
        let range = Some((at(1, 0), at(3, 4)));
        assert_eq!(place("main.rs:2-4:5"), ("main.rs", range));
        assert_eq!(place("main.rs:4-2"), ("main.rs", same(3, 0)));
        assert_eq!(place(":12"), (":12", None));
        assert_eq!(place("@main:3"), ("@main:3", None));
        assert_eq!(place("@a/main:3").1, None);
        assert_eq!(place("lib/@a/main:3"), ("lib/@a/main", same(2, 0)));
    }

    #[test]
    fn files_of_the_history_do_not_come_twice() {
        let root = PathBuf::from(if cfg!(windows) { "C:\\work" } else { "/work" });
        let project = workspace::Project::single(root.clone());
        let known = |name: &str| Known::new(&project, root.join(name));
        let files = [known("src/main.rs"), known("tests/main.rs"), known("a.txt")];
        assert_eq!(files[2].detail, "");
        assert_eq!(files[0].detail, "src");
        let listed = HashSet::from([root.join("src/main.rs")]);
        let query = fuzzy::Query::new("main");
        let found = compare(&files, &listed, &query, || false);
        let paths: Vec<_> = found.iter().map(|(file, _)| &file.path).collect();
        assert_eq!(paths, [&root.join("tests/main.rs")]);
        assert_eq!(found[0].1.title.len(), 1);
        assert!(compare(&files, &listed, &query, || true).is_empty());
    }

    #[test]
    fn typed_paths_reach_files_that_the_search_leaves_out() {
        let dir = tempfile::tempdir().unwrap();
        let root = workspace::canonicalize(dir.path()).unwrap();
        std::fs::create_dir(root.join("out")).unwrap();
        std::fs::write(root.join("out/a.txt"), "").unwrap();
        let roots = [root.clone()];
        assert_eq!(typed_paths("out/a.txt", &roots), [root.join("out/a.txt")]);
        let whole = root.join("out/a.txt");
        assert_eq!(typed_paths(whole.to_str().unwrap(), &[]), [whole]);
        assert!(typed_paths("out/b.txt", &roots).is_empty());
        assert!(typed_paths("out", &roots).is_empty());
    }
}
