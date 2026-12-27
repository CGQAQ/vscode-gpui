//! Finds the repositories of the window, reads what Git says about them, and
//! asks before one opens that is somewhere else.
use super::*;
use crate::remote;
use flow::{Flow, Step};
use host::PickItem;
use repositories::Known;
use repository::Reading;
use repository::discovery::{self, Around, Excess, Found, Kind, Place, Request, Rules};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, time::Instant};

pub(in crate::workbench) const OPEN: &str = "git.openRepository";
pub(in crate::workbench) const CLOSE: &str = "git.close";
pub(in crate::workbench) const CLOSE_OTHERS: &str = "git.closeOtherRepositories";
pub(in crate::workbench) const REOPEN: &str = "git.reopenClosedRepositories";
pub(in crate::workbench) const AROUND: &str = "git.openRepositoriesInParentFolders";
pub(in crate::workbench) const FOREIGN: &str = "git.manageUnsafeRepositories";
/// The same for the row that has the menu.
pub(in crate::workbench) const CLOSE_ROW: &str = "git.close?row";
pub(in crate::workbench) const CLOSE_OTHER_ROWS: &str = "git.closeOtherRepositories?row";

/// The same for a row with a worktree.
pub(in crate::workbench) const TREE_HERE: &str = "git.openWorktree?row";
pub(in crate::workbench) const TREE_NEW: &str = "git.openWorktreeInNewWindow?row";
pub(in crate::workbench) const TREE_DELETE: &str = "git.deleteWorktree?row";

/// What to do with a repository around the folders.
const PARENTS: &str = "git.openRepositoryInParentFolders";

/// Looking at all repositories takes at most a tenth of the time.
const SHARE: u32 = 10;
/// With one repository there is only its folder to look at.
const PAUSES: [Duration; 2] = [Duration::from_secs(4), Duration::from_secs(20)];

pub(in crate::workbench) fn handles(id: &str) -> bool {
    matches!(id, OPEN | CLOSE | CLOSE_OTHERS | REOPEN | AROUND | FOREIGN) || id.ends_with("?row")
}

/// What the next session has to know.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(in crate::workbench) struct Memory {
    /// Somebody closed these. They stay away until somebody opens them.
    closed: BTreeSet<PathBuf>,
    /// Somebody opened these, although they are in no folder of the window.
    opened: BTreeSet<PathBuf>,
    /// The rows that somebody has opened in the list, once there are any.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) open: Option<artifacts::Open>,
}

impl Memory {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// What the note in the corner is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::workbench) enum Note {
    Around,
    Foreign,
}

/// What the settings say about the search.
#[derive(Debug, PartialEq, Eq)]
struct Scope {
    folders: Vec<(PathBuf, Rules)>,
    below: bool,
    beside: bool,
    ignored: Vec<PathBuf>,
}

#[derive(Default)]
pub(in crate::workbench) struct Finding {
    pub memory: Memory,
    scope: Option<Scope>,
    /// Whether the search has ended once.
    pub looked: bool,
    pub around: BTreeSet<PathBuf>,
    /// They belong to somebody else, with the name that Git has for them.
    pub foreign: BTreeMap<PathBuf, String>,
    pub closed: BTreeSet<PathBuf>,
    pub note: Option<Note>,
    /// Somebody has seen a note about these.
    told: BTreeSet<PathBuf>,
    complained: BTreeSet<Excess>,
    /// They wait for somebody to trust them.
    pub unsure: Vec<Place>,
    refused: BTreeSet<PathBuf>,
    asking: bool,
    wait_until: Option<Instant>,
    /// Read also those that take long.
    every: bool,
    pub task: Option<Task<()>>,
    /// Commands of extensions that end with the search.
    callers: Vec<async_channel::Sender<()>>,
    last_id: usize,
}

impl Finding {
    /// Look for repositories without a pause.
    pub fn hurry(&mut self) {
        self.wait_until = None;
        self.every = true;
        self.task = None;
    }

    /// Nothing is left to look for or to ask.
    fn answer_callers(&mut self) {
        if self.task.is_none() && self.unsure.is_empty() && !self.asking {
            self.callers.clear();
        }
    }
}

fn paths(value: &Value) -> Vec<String> {
    let all = value.as_array().into_iter().flatten();
    all.filter_map(Value::as_str).map(str::to_owned).collect()
}

/// The words for one or for several of them.
fn plural<'a>(count: usize, one: &'a str, more: &'a str) -> &'a str {
    if count == 1 { one } else { more }
}

impl Note {
    fn text(self, count: usize) -> &'static str {
        match self {
            Self::Around => plural(
                count,
                "A git repository was found in the parent folders of the workspace or the open file(s). Would you like to open the repository?",
                "Git repositories were found in the parent folders of the workspace or the open file(s). Would you like to open the repositories?",
            ),
            Self::Foreign => plural(
                count,
                "The git repository in the current folder is potentially unsafe as the folder is owned by someone other than the current user.",
                "The git repositories in the current folder are potentially unsafe as the folders are owned by someone other than the current user.",
            ),
        }
    }

    pub fn answers(self) -> &'static [&'static str] {
        match self {
            Self::Around => &["Yes", "Always", "Never"],
            Self::Foreign => &["Manage Unsafe Repositories"],
        }
    }
}

impl Workbench {
    fn finding_rules(&self, at: &Path) -> Rules {
        let setting = |key| self.git_setting_in(at, key);
        let limit = |on: bool, key, usual| {
            let most = setting(key).as_u64().unwrap_or(usual);
            on.then_some(most as usize)
        };
        Rules {
            enabled: self.git_enabled(at),
            around: match setting("openRepositoryInParentFolders").as_str() {
                Some("always") => Around::Always,
                Some("never") => Around::Never,
                _ => Around::Prompt,
            },
            depth: match setting("repositoryScanMaxDepth").as_i64().unwrap_or(1) {
                -1 => None,
                depth => Some(depth.max(0) as usize),
            },
            skipped: match setting("repositoryScanIgnoredFolders") {
                Value::Null => vec!["node_modules".into()],
                names => paths(names),
            },
            more: paths(setting("scanRepositories")),
            submodules: limit(
                *setting("detectSubmodules") != false,
                "detectSubmodulesLimit",
                10,
            ),
            worktrees: limit(
                *setting("detectWorktrees") == true,
                "detectWorktreesLimit",
                50,
            ),
        }
    }

    fn finding_scope(&self) -> Scope {
        let folders = self.workspace.project.on_disks();
        let folders = folders.map(|(_, folder)| {
            let rules = self.finding_rules(&folder.path);
            (folder.path.clone(), rules)
        });
        let folders = folders.collect::<Vec<_>>();
        let detection = self.settings.get("git.autoRepositoryDetection", "");
        let [below, beside] = match detection.as_str() {
            Some("subFolders") => [true, false],
            Some("openEditors") => [false, true],
            _ => [*detection != false; 2],
        };
        let ignored = paths(self.settings.get("git.ignoredRepositories", ""));
        let ignored = ignored.iter().flat_map(|path| {
            let from_folders = (folders.iter()).map(move |(folder, _)| match remote::is(folder) {
                true => ground::typed(folder, path),
                false => folder.join(path),
            });
            // An absolute path is the same from each folder.
            from_folders.chain([PathBuf::from(path)])
        });
        Scope {
            ignored: ignored
                .filter_map(|path| workspace::canonicalize(path).ok())
                .collect(),
            folders,
            below,
            beside,
        }
    }

    /// Go on with what the last session knew.
    pub(in crate::workbench) fn recall_repositories(
        &mut self,
        memory: Memory,
        cx: &mut Context<Self>,
    ) {
        if self.repositories.finding.memory == memory {
            return;
        }
        let closed: Vec<_> = memory.closed.iter().cloned().collect();
        self.leave_repositories(&closed);
        self.repositories.finding.memory = memory;
        if self.git_may_run() {
            self.look_again(cx);
        }
    }

    /// Whether other repositories can be there than the last time.
    pub(super) fn finds_others(&self) -> bool {
        let scope = self.repositories.finding.scope.as_ref();
        scope.is_some_and(|scope| *scope != self.finding_scope())
    }

    fn finding_request(&self, scope: &Scope) -> Request {
        let files = self.tabs.iter().filter_map(Tab::file);
        let around: BTreeSet<_> = files
            .filter_map(Path::parent)
            .filter(|_| scope.beside)
            .collect();
        let around = around.into_iter();
        let finding = &self.repositories.finding;
        Request {
            ignored: scope.ignored.clone(),
            beside: around
                .map(|path| (path.to_owned(), self.finding_rules(path)))
                .collect(),
            folders: scope.folders.clone(),
            below: scope.below,
            open: (self.repositories.all.iter())
                .map(|known| known.place.clone())
                .collect(),
            wanted: finding.memory.opened.iter().cloned().collect(),
            closed: finding.memory.closed.clone(),
        }
    }

    /// Find the repositories of this window, and read all that Git does not
    /// show right now.
    pub(super) fn find_repositories(&mut self, cx: &mut Context<Self>) {
        let finding = &self.repositories.finding;
        let waits = |until: Instant| Instant::now() < until;
        if finding.task.is_some() || finding.wait_until.is_some_and(waits) {
            return;
        }
        let scope = self.finding_scope();
        let request = self.finding_request(&scope);
        self.repositories.finding.scope = Some(scope);
        let start = Instant::now();
        let look = cx.background_spawn(async move { discovery::look(&request) });
        let task = cx.spawn(async move |this, cx| {
            let found = look.await;
            let Ok(rest) = this.update(cx, |app, cx| app.take_found(found, cx)) else {
                return;
            };
            let (sender, states) = async_channel::unbounded();
            let count = rest.len();
            let read = cx.background_spawn(async move { discovery::read_all(&rest, &sender) });
            let mut news = false;
            while let Ok((root, git)) = states.recv().await {
                let step = this.update(cx, |app, cx| app.take_state(&root, git, cx));
                let Ok(is_new) = step else { return };
                news |= is_new;
            }
            read.await;
            let _ = this.update(cx, |app, cx| {
                // Rows of all repositories should not be old.
                let several = app.changes.together.on;
                let pause = PAUSES[usize::from(count > 0 && !several)];
                let finding = &mut app.repositories.finding;
                finding.task = None;
                finding.wait_until = Some(Instant::now() + pause.max(start.elapsed() * SHARE));
                finding.answer_callers();
                if news {
                    app.send(json!({"type":"gitUpdated"}));
                }
                let shown = app.repositories.shown;
                let graph = app.graph_repository();
                if graph.is_some_and(|known| Some(known.id) != shown) {
                    app.look_at_graph(cx);
                }
            });
        });
        self.repositories.finding.task = Some(task);
    }

    /// The same at once, for checks that do not wait.
    #[cfg(feature = "smoke")]
    pub(super) fn find_now(&mut self, cx: &mut Context<Self>) {
        let found = discovery::look(&self.finding_request(&self.finding_scope()));
        for (root, reading) in self.take_found(found, cx) {
            self.take_state(&root, Repository::load_as(&root, reading), cx);
        }
    }

    /// Whether a repository needs a question because it is somewhere else.
    fn is_strange(&self, place: &Place, open: &[PathBuf]) -> bool {
        let project = &self.workspace.project;
        let is_ours = |root: &PathBuf| project.folder(root).is_some() || open.contains(root);
        !is_ours(&place.root)
            && !place.parent.as_ref().is_some_and(is_ours)
            && !trust::trusts(&place.root)
    }

    /// Follow what the search has found. The other repositories are still to
    /// be read.
    fn take_found(&mut self, found: Found, cx: &mut Context<Self>) -> Vec<(PathBuf, Reading)> {
        if !self.git_may_run() {
            return vec![];
        }
        let mut open = self.known_roots();
        let mut old = std::mem::take(&mut self.repositories.all);
        let before = old.len();
        let shown = self.repositories.shown;
        let mut all: Vec<Known> = vec![];
        let mut unsure = vec![];
        for place in found.open {
            if let Some(ix) = old.iter().position(|known| known.place.root == place.root) {
                let known = old.remove(ix);
                all.push(Known { place, ..known });
            } else if self.is_strange(&place, &open) {
                unsure.push(place);
            } else {
                open.push(place.root.clone());
                self.repositories.finding.last_id += 1;
                all.push(Known {
                    id: self.repositories.finding.last_id,
                    place,
                    git: Repository::default(),
                    count: 0,
                });
            }
        }
        let is_shown = |known: &Known| Some(known.id) == shown;
        if self.git_is_busy(cx) {
            // It goes when Git is done with it.
            all.extend(old.extract_if(.., |known| is_shown(known)));
        }
        let mut news = all.len() != before || !old.is_empty();
        self.repositories.all = all;
        if !self.repositories.all.iter().any(is_shown) {
            self.git_task = None;
            self.git = Repository::default();
            self.changes.forget(None);
            self.repositories.shown = None;
            self.show_first(cx);
            news = true;
        }

        let finding = &mut self.repositories.finding;
        unsure.retain(|place| !finding.refused.contains(&place.root));
        if !unsure.is_empty() {
            // The next frame asks.
            cx.notify();
        }
        finding.unsure = unsure;
        news |= finding.around != found.around
            || finding.foreign != found.foreign
            || finding.closed != found.closed
            || !finding.looked;
        finding.looked = true;
        finding.around = found.around;
        finding.foreign = found.foreign;
        finding.closed = found.closed;
        for excess in found.excess {
            if self.repositories.finding.complained.insert(excess.clone()) {
                let text = format!(
                    "The \"{}\" repository has {} {} which won't be opened automatically. You can still open each one individually by opening a file within.",
                    name(&excess.root),
                    excess.count,
                    excess.what,
                );
                self.message("warn", text, cx);
            }
        }
        self.note_places();
        if self.repositories.shown.is_none() {
            self.git_folders.asked = Some(self.git_root().to_owned());
        }
        if news {
            self.repositories.follow_again();
            self.send(json!({"type":"gitUpdated"}));
            self.refresh_git_gutters(cx);
            self.sync_blame(true, cx);
            self.refresh_timeline(false, cx);
            cx.notify();
        }
        // One with too many changes waits for somebody to ask for it.
        let every = std::mem::take(&mut self.repositories.finding.every);
        let all = self.repositories.all.iter();
        all.filter(|known| self.repositories.shown != Some(known.id))
            .filter(|known| every || known.git.limited.is_none())
            .map(|known| (known.place.root.clone(), self.reading(&known.place.root)))
            .collect()
    }

    /// Show the repository of the active editor, or else the first one.
    fn show_first(&mut self, cx: &mut Context<Self>) {
        let file = self.changed_file().map(|(path, _)| path);
        let state = &self.repositories;
        let own = file.as_deref().and_then(|file| state.around(file));
        let next = own.or(state.all.first()).map(|known| known.id);
        self.repositories.shown = next;
        if next.is_some() {
            self.read_shown(cx);
        }
    }

    fn take_state(&mut self, root: &Path, git: Repository, cx: &mut Context<Self>) -> bool {
        self.check_limit(root, &git, cx);
        let count = self.counting(root).count(&git.changes);
        let shown = self.repositories.shown;
        let mut all = self.repositories.all.iter_mut();
        let Some(known) = all.find(|known| known.place.root == root && Some(known.id) != shown)
        else {
            return false;
        };
        let is_new = known.git != git;
        if is_new || known.count != count {
            (known.git, known.count) = (git, count);
            cx.notify();
        }
        is_new
    }

    /// The settings can count other changes than before.
    pub(super) fn count_again(&mut self) {
        let all = self.repositories.all.iter();
        let counts: Vec<_> = all
            .map(|known| self.counting(&known.place.root).count(&known.git.changes))
            .collect();
        for (known, count) in self.repositories.all.iter_mut().zip(counts) {
            known.count = count;
        }
    }

    /// A file can bring a repository that the window does not know yet.
    pub(super) fn look_beside(&mut self, file: &Path, cx: &mut Context<Self>) {
        let finding = &self.repositories.finding;
        if !finding.looked || self.repositories.around(file).is_some() {
            return;
        }
        let Some(folder) = file.parent().map(Path::to_owned) else {
            return;
        };
        if !remote::is(&folder) {
            return self.look_at_top(discovery::top_of(&folder), cx);
        }
        let look = cx.background_spawn(async move { discovery::top_of(&folder) });
        cx.spawn(async move |this, cx| {
            let top = look.await;
            let _ = this.update(cx, |app, cx| app.look_at_top(top, cx));
        })
        .detach();
    }

    fn look_at_top(&mut self, top: Option<PathBuf>, cx: &mut Context<Self>) {
        let finding = &self.repositories.finding;
        let is_known = |root: &PathBuf| {
            finding.around.contains(root)
                || finding.closed.contains(root)
                || finding.foreign.contains_key(root)
                || finding.refused.contains(root)
        };
        if top.is_some_and(|root| !is_known(&root)) {
            self.look_again(cx);
        }
    }

    /// Say once that there are repositories which do not open by themselves.
    fn note_places(&mut self) {
        let asks = self.settings.get(PARENTS, "");
        let asks = !matches!(asks.as_str(), Some("always" | "never"));
        let has_open = !self.repositories.all.is_empty();
        let finding = &mut self.repositories.finding;
        let around: Vec<_> = finding.around.difference(&finding.told).cloned().collect();
        let foreign = finding.foreign.keys();
        let foreign: Vec<_> = foreign
            .filter(|root| !finding.told.contains(*root))
            .cloned()
            .collect();
        if asks && !around.is_empty() {
            finding.note = Some(Note::Around);
            finding.told.extend(around);
        } else if !foreign.is_empty() {
            // Without a repository Source Control says the same.
            if has_open {
                finding.note = Some(Note::Foreign);
            }
            finding.told.extend(foreign);
        }
        match finding.note {
            Some(Note::Around) if finding.around.is_empty() || !asks => finding.note = None,
            Some(Note::Foreign) if finding.foreign.is_empty() => finding.note = None,
            _ => {}
        }
    }

    pub(in crate::workbench) fn repository_note(&self) -> Option<(Note, &'static str)> {
        let finding = &self.repositories.finding;
        let note = finding.note?;
        let count = match note {
            Note::Around => finding.around.len(),
            Note::Foreign => finding.foreign.len(),
        };
        Some((note, note.text(count)))
    }

    pub(in crate::workbench) fn answer_repository_note(
        &mut self,
        answer: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.repositories.finding.note = None;
        cx.notify();
        match answer {
            "Yes" => self.finding_command(AROUND, w, cx),
            name @ ("Always" | "Never") => {
                let value = json!(name.to_lowercase());
                if let Err(error) = self.write_preference(false, PARENTS, value, cx) {
                    let text = format!("Could not save the choice. {error:#}");
                    self.message("warn", text, cx);
                }
                if name == "Always" {
                    let around = self.repositories.finding.around.clone();
                    self.open_places(around, cx);
                }
            }
            _ => self.finding_command(FOREIGN, w, cx),
        }
    }

    /// Open these, also if they were closed or are somewhere else.
    fn open_places(&mut self, roots: impl IntoIterator<Item = PathBuf>, cx: &mut Context<Self>) {
        let project = &self.workspace.project;
        let finding = &mut self.repositories.finding;
        finding.callers.extend(self.git_folders.caller.take());
        for root in roots {
            finding.memory.closed.remove(&root);
            finding.refused.remove(&root);
            finding.around.remove(&root);
            if project.folder(&root).is_none() {
                finding.memory.opened.insert(root);
            }
        }
        self.look_again(cx);
        self.repositories.finding.answer_callers();
    }

    /// Forget these for now.
    pub(super) fn leave_repositories(&mut self, roots: &[PathBuf]) {
        let shown = self.repositories.shown_root();
        if shown.is_some_and(|shown| roots.iter().any(|root| root == shown)) {
            self.repositories.shown = None;
            self.git_task = None;
            self.git = Repository::default();
            self.changes.forget(None);
        }
        let all = &mut self.repositories.all;
        all.retain(|known| !roots.contains(&known.place.root));
        (self.repositories.at, self.repositories.part) = (None, None);
    }

    /// Close repositories until somebody opens them again.
    fn close_places(&mut self, roots: Vec<PathBuf>, cx: &mut Context<Self>) {
        self.leave_repositories(&roots);
        for root in roots {
            let finding = &mut self.repositories.finding;
            finding.memory.opened.remove(&root);
            finding.closed.insert(root.clone());
            finding.memory.closed.insert(root);
        }
        if self.repositories.shown.is_none() {
            self.show_first(cx);
        }
        self.send(json!({"type":"gitUpdated"}));
        self.refresh_git_gutters(cx);
        self.sync_blame(true, cx);
        self.look_again(cx);
        cx.notify();
    }

    /// Ask whether a repository outside of the folders can be trusted.
    pub(super) fn ask_about_places(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let finding = &mut self.repositories.finding;
        if finding.asking || finding.unsure.is_empty() {
            return;
        }
        let place = finding.unsure.remove(0);
        finding.asking = true;
        let around = place.root.clone();
        cx.defer_here(w, move |app, w, cx| {
            app.free_flow(w, cx, async move |flow| {
                let text = format!(
                    "You are opening a repository from a location that is not trusted. Do you trust the authors of the files in the repository you are opening?\n\n{}",
                    remote::full_label(&around)
                );
                let answer = flow.ask(&text, &["Trust Folder & Continue"]).await;
                flow.app(|app, _, cx| {
                    app.repositories.finding.asking = false;
                    if answer.is_ok() {
                        if let Err(error) = trust::trust(&around) {
                            let text = format!("Could not save the choice. {error:#}");
                            app.message("warn", text, cx);
                        }
                        return app.look_again(cx);
                    }
                    let finding = &mut app.repositories.finding;
                    finding.memory.opened.remove(&around);
                    finding.refused.insert(around);
                    finding.answer_callers();
                    cx.notify();
                })
            });
        });
    }

    /// Whether such a command can do something now.
    pub(super) fn finding_command_fits(&self, id: &str) -> bool {
        let finding = &self.repositories.finding;
        match id {
            CLOSE => !self.repositories.all.is_empty(),
            CLOSE_OTHERS => self.repositories.all.len() > 1,
            REOPEN => !finding.closed.is_empty(),
            AROUND => !finding.around.is_empty(),
            FOREIGN => !finding.foreign.is_empty(),
            _ => !id.ends_with("?row"),
        }
    }

    pub(in crate::workbench) fn finding_command(
        &mut self,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let finding = &self.repositories.finding;
        let row = match self.repositories.at {
            Some(repositories::Id::Git(id)) => self.repositories.get(id),
            _ => None,
        };
        let row = row.map(|known| known.place.root.clone());
        match id {
            OPEN => self.free_flow(w, cx, async |flow| flow.open_repository().await),
            CLOSE => self.free_flow(w, cx, async |flow| flow.close_repository(false).await),
            CLOSE_OTHERS => self.free_flow(w, cx, async |flow| flow.close_repository(true).await),
            CLOSE_ROW => {
                if let Some(root) = row {
                    self.close_places(vec![root], cx);
                }
            }
            CLOSE_OTHER_ROWS => {
                if let Some(root) = row {
                    self.close_others(&root, cx);
                }
            }
            TREE_HERE | TREE_NEW | TREE_DELETE => {
                if let Some(root) = row {
                    self.worktree_row(id, root, w, cx);
                }
            }
            REOPEN => {
                let all = finding.closed.iter().cloned().collect();
                let place = "Pick a repository to reopen";
                self.free_flow(w, cx, async move |flow| {
                    let roots = flow.pick_places(place, all).await?;
                    flow.app(|app, _, cx| app.open_places(roots, cx))
                });
            }
            AROUND => {
                let all = finding.around.iter().cloned().collect();
                let place = "Pick a repository to open";
                self.free_flow(w, cx, async move |flow| {
                    let roots = flow.pick_places(place, all).await?;
                    flow.app(|app, _, cx| app.open_places(roots, cx))
                });
            }
            FOREIGN => {
                let all = finding.foreign.keys().cloned().collect();
                self.free_flow(w, cx, async move |flow| flow.call_safe(all).await);
            }
            _ => {}
        }
    }

    pub(super) fn worktree_row(
        &mut self,
        id: &str,
        root: PathBuf,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = id.trim_end_matches("?row");
        if id == "git.deleteWorktree" {
            // No worktree can delete itself.
            let Some(main) = self.main_of(&root) else {
                let text = "You cannot delete the worktree you are currently in. Please switch to the main repository first.";
                return self.message("error", text, cx);
            };
            self.show_repository(repositories::Id::Git(main), w, cx);
            if self.repositories.shown != Some(main) {
                return;
            }
        }
        self.worktree_command(id, Some(root), w, cx);
    }

    /// The open repository that a worktree belongs to.
    pub(in crate::workbench) fn main_of(&self, root: &Path) -> Option<usize> {
        let mut all = self.repositories.all.iter();
        let own = all.find(|known| known.place.root == root)?;
        let parent = own.place.parent.as_ref()?;
        let mut all = self.repositories.all.iter();
        all.find(|known| known.place.root == *parent)
            .map(|known| known.id)
    }

    fn close_others(&mut self, root: &Path, cx: &mut Context<Self>) {
        let mut roots = self.known_roots();
        roots.retain(|other| other != root);
        self.close_places(roots, cx);
    }

    /// The same for a repository or a folder that an extension names.
    pub(super) fn finding_named(&mut self, id: &str, path: &Path, cx: &mut Context<Self>) -> bool {
        let path = workspace::canonicalize(path).unwrap_or_else(|_| path.to_owned());
        let root = self.repositories.around(&path);
        let root = root.map(|known| known.place.root.clone());
        match (id, root) {
            (OPEN, _) if remote::is(&path) => {
                let top = cx.background_spawn(async move { discovery::top_of(&path) });
                cx.spawn(async move |this, cx| {
                    let top = top.await;
                    let _ = this.update(cx, |app, cx| app.open_places(top, cx));
                })
                .detach();
            }
            (OPEN, _) => self.open_places(discovery::top_of(&path), cx),
            (CLOSE, Some(root)) => self.close_places(vec![root], cx),
            (CLOSE_OTHERS, Some(root)) => self.close_others(&root, cx),
            _ => return false,
        }
        true
    }
}

impl Flow {
    async fn open_repository(&mut self) -> Step {
        let folder = self.pick_folder("Open Repository").await?;
        let folder = workspace::canonicalize(&folder).unwrap_or(folder);
        let at = folder.clone();
        let top = self.background(async move { discovery::top_of(&at) }).await;
        match top {
            Some(root) => self.app(|app, _, cx| app.open_places([root], cx)),
            None => flow::Stop::info(format!(
                "There is no Git repository in \"{}\".",
                remote::label(&folder)
            )),
        }
    }

    /// Choose one of the open repositories. A single one needs no question.
    async fn pick_known(&mut self) -> Step<PathBuf> {
        let rows = self.app(|app, _, _| {
            let mut rows = vec![];
            for known in &app.repositories.all {
                let state = app.repository_labels(known);
                rows.push((known.place.root.clone(), known.place.kind, state));
            }
            rows
        })?;
        if let [(root, ..)] = rows.as_slice() {
            return Ok(root.clone());
        }
        let items = rows
            .iter()
            .enumerate()
            .map(|(handle, (root, kind, state))| PickItem {
                handle,
                label: name(root),
                description: Some(state.clone()),
                detail: Some(remote::label(root)),
                glyph: Some(icons::drawn(kind.glyph().1)),
                ..Default::default()
            });
        let (row, _) = self.choose("Choose a repository", items.collect()).await?;
        Ok(rows[row].0.clone())
    }

    async fn close_repository(&mut self, others: bool) -> Step {
        let root = self.pick_known().await?;
        self.app(|app, _, cx| match others {
            true => app.close_others(&root, cx),
            false => app.close_places(vec![root], cx),
        })
    }

    /// Choose one of these, or all of them.
    async fn pick_places(&mut self, place: &str, all: Vec<PathBuf>) -> Step<Vec<PathBuf>> {
        if all.is_empty() {
            return Err(flow::Stop::Quiet);
        }
        let mut all = all;
        all.sort_by_key(|root| name(root).to_lowercase());
        let rows = all.iter().enumerate();
        let mut rows: Vec<_> = rows
            .map(|(handle, root)| PickItem {
                handle,
                label: name(root),
                description: Some(remote::label(root)),
                ..Default::default()
            })
            .collect();
        if all.len() > 1 {
            rows.push(PickItem {
                handle: all.len(),
                label: "All Repositories".into(),
                ..Default::default()
            });
        }
        let (row, _) = self.choose(place, rows).await?;
        Ok(match all.get(row) {
            Some(root) => vec![root.clone()],
            None => all,
        })
    }

    /// Git reads such a repository only after the user has said so in the
    /// configuration for all repositories.
    async fn call_safe(&mut self, all: Vec<PathBuf>) -> Step {
        let place = "Pick a repository to mark as safe and open";
        let roots = self.pick_places(place, all).await?;
        for root in roots {
            let own = self.app(|app, _, _| app.repositories.finding.foreign.get(&root).cloned())?;
            let Some(own) = own else { continue };
            let folder = root.clone();
            let work = self.background(async move { discovery::call_safe(&folder, &own) });
            work.await.map_err(flow::Stop::Failed)?;
            self.app(|app, _, _| app.repositories.finding.foreign.remove(&root))?;
        }
        self.app(|app, _, cx| app.look_again(cx))
    }
}

impl Kind {
    /// The picture of such a repository, and its name for icon themes.
    pub fn glyph(self) -> (&'static str, char) {
        match self {
            Self::Repository => ("repo", '\u{ea62}'),
            Self::Submodule => ("archive", '\u{ea98}'),
            Self::Worktree => ("list-tree", '\u{eb86}'),
        }
    }
}
