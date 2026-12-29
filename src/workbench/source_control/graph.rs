//! The graph of commits below the changes in Source Control.
pub(in crate::workbench) mod acts;
#[cfg(test)]
mod lane_cases;
pub(in crate::workbench) mod lanes;
pub(in crate::workbench) mod names;
mod place;
use super::*;
use crate::workbench::locale::say;
use changes::{Item, Look as FileLook, Mode, Sort};
use gpui::ScrollStrategy;
use lanes::{Kind, Look, Node};
use names::Filter;
#[cfg(feature = "smoke")]
pub(in crate::workbench) use repository::graph::seed;
use repository::graph::{self as history, Commit};
pub(in crate::workbench) use repository::graph::{Changed, Kind as RefKind, Ref, Refs};
use serde::{Deserialize, Serialize};
use several::Span;
use std::{collections::BTreeSet, sync::Arc};

pub(in crate::workbench) const FOCUS: &str = "workbench.scm.history.focus";
pub(in crate::workbench) const NAMES: &str = "workbench.scm.action.graph.pickHistoryItemRefs";
pub(in crate::workbench) const CURRENT: &str =
    "workbench.scm.action.graph.revealCurrentHistoryItem";
pub(in crate::workbench) const REFRESH: &str = "workbench.scm.action.graph.refresh";
pub(in crate::workbench) const LIST: &str = "workbench.scm.action.graph.setListViewMode";
pub(in crate::workbench) const TREE: &str = "workbench.scm.action.graph.setTreeViewMode";
pub(in crate::workbench) const VIEW: &str = "workbench.scm.action.graph.viewChanges";
pub(in crate::workbench) const REPOSITORY: &str = "workbench.scm.action.graph.pickRepository";
pub(in crate::workbench) const FILE: &str = "workbench.scm.action.graph.openFile";
pub(in crate::workbench) const COPY_ID: &str = "git.copyCommitId";
pub(in crate::workbench) const COPY_MESSAGE: &str = "git.copyCommitMessage";

pub(in crate::workbench) fn handles(id: &str) -> bool {
    id == FOCUS || acts_inside(id)
}

/// Commands that need the graph or one of its commits.
pub(in crate::workbench) fn acts_inside(id: &str) -> bool {
    matches!(
        id,
        NAMES | CURRENT | REFRESH | LIST | TREE | VIEW | REPOSITORY | FILE | COPY_ID | COPY_MESSAGE
    ) || acts::known(id).is_some()
}

/// The least height of the rows, and what stays for the changes above them.
const LEAST: f32 = 66.;
const ABOVE: f32 = 300.;

/// What the window remembers for its folder.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(in crate::workbench) struct Memory {
    pub closed: bool,
    /// How high the rows are, once someone moved the edge.
    pub height: Option<f32>,
    mode: Option<Mode>,
    filters: BTreeMap<PathBuf, Filter>,
}

#[derive(Clone, Debug, PartialEq)]
pub(in crate::workbench) enum Place {
    Commit,
    Folder(PathBuf),
    File(PathBuf),
    /// Files are on their way, or can't be read.
    Note(String),
    More,
}

#[derive(Clone, Debug, PartialEq)]
pub(in crate::workbench) struct Row {
    pub node: usize,
    pub place: Place,
    pub depth: usize,
    pub open: Option<bool>,
    /// The file of the commit.
    pub item: usize,
    /// Names of folders that share this row.
    pub names: String,
}

impl Row {
    fn new(node: usize, place: Place, depth: usize) -> Self {
        Self {
            node,
            place,
            depth,
            open: None,
            item: 0,
            names: String::new(),
        }
    }
}

enum Files {
    Loading { _load: Task<()> },
    Ready(Vec<Changed>),
    Failed(String),
}

pub(in crate::workbench) struct Graph {
    pub memory: Memory,
    /// The repository that somebody chose for the graph.
    own: Option<PathBuf>,
    pub(super) root: Option<PathBuf>,
    look: Look,
    files_look: FileLook,
    commits: Vec<Commit>,
    pub nodes: Vec<Node>,
    pub rows: Vec<Row>,
    /// The history has no more commits.
    complete: bool,
    /// Commits that show their files.
    open: BTreeMap<Arc<str>, Files>,
    closed: BTreeSet<(Arc<str>, PathBuf)>,
    pub selected: Option<(Arc<str>, Place)>,
    /// Names moved while someone reads further down.
    pub outdated: bool,
    pub error: Option<String>,
    loaded: bool,
    pub visible: bool,
    looking: Option<Task<()>>,
    loading: Option<Task<()>>,
    pub scroll: UniformListScrollHandle,
    pub focus: FocusHandle,
    /// What rows need to have, while a search hides the others.
    pub wanted: Option<tree_find::Query>,
}

impl Graph {
    pub fn new(cx: &gpui::App) -> Self {
        Self {
            memory: Memory::default(),
            own: None,
            root: None,
            look: Look::default(),
            files_look: FileLook::default(),
            commits: vec![],
            nodes: vec![],
            rows: vec![],
            complete: false,
            open: BTreeMap::new(),
            closed: BTreeSet::new(),
            selected: None,
            outdated: false,
            error: None,
            loaded: false,
            visible: false,
            looking: None,
            loading: None,
            scroll: UniformListScrollHandle::new(),
            focus: cx.focus_handle().tab_stop(true),
            wanted: None,
        }
    }

    pub fn is_tree(&self) -> bool {
        self.files_look.mode == Mode::Tree
    }

    pub fn loading(&self) -> bool {
        self.loading.is_some() || !self.loaded
    }

    pub fn root(&self) -> Option<&Path> {
        self.root.as_deref()
    }

    pub fn refs(&self) -> &Refs {
        &self.look.refs
    }

    pub fn filter(&self) -> &Filter {
        let root = self.root.as_ref();
        root.and_then(|root| self.memory.filters.get(root))
            .unwrap_or(&Filter::Auto)
    }

    fn set_filter(&mut self, filter: Filter) {
        let Some(root) = self.root.clone() else {
            return;
        };
        if filter == Filter::Auto {
            self.memory.filters.remove(&root);
        } else {
            self.memory.filters.insert(root, filter);
        }
    }

    /// Whether the current commit can be in the graph.
    pub fn has_head(&self) -> bool {
        let head = self.look.refs.head.as_ref();
        head.is_some_and(|head| match self.filter() {
            Filter::Names(names) => names.contains(&head.id),
            _ => true,
        })
    }

    pub fn position(&self) -> Option<usize> {
        let (id, place) = self.selected.as_ref()?;
        self.rows
            .iter()
            .position(|row| row.place == *place && self.id(row) == id)
    }

    fn id(&self, row: &Row) -> &Arc<str> {
        &self.nodes[row.node].commit.id
    }

    pub(in crate::workbench) fn select(&mut self, row: usize, strategy: ScrollStrategy) {
        if let Some(found) = self.rows.get(row) {
            self.selected = Some((self.id(found).clone(), found.place.clone()));
            self.scroll.scroll_to_item(row, strategy);
        }
    }

    fn more(&self) -> bool {
        !self.complete && self.nodes.last().is_some_and(|node| !node.below.is_empty())
    }

    pub fn files(&self, node: usize) -> &[Changed] {
        match self.open.get(&self.nodes[node].commit.id) {
            Some(Files::Ready(files)) => files,
            _ => &[],
        }
    }

    /// What the files of a row are compared with.
    fn compared(&self, node: &Node) -> Option<(String, Option<String>)> {
        let commit = |name: &Option<Ref>| Some(name.as_ref()?.commit.clone());
        Some(match node.kind {
            Kind::Incoming => (commit(&self.look.refs.remote)?, self.look.common.clone()),
            Kind::Outgoing => (commit(&self.look.refs.head)?, self.look.common.clone()),
            _ => {
                let parent = node.commit.parents.first();
                let parent = parent.map(|id| id.to_string());
                (node.commit.id.to_string(), parent)
            }
        })
    }

    /// All files of a row, for a tab. `short` is the length of a commit's name.
    fn span(&self, node: &Node, short: usize) -> Option<Span> {
        let (commit, parent) = self.compared(node)?;
        let subject = &node.commit.subject;
        let refs = &self.look.refs;
        let ends = match node.kind {
            Kind::Incoming => Some([&refs.head, &refs.remote]),
            Kind::Outgoing => Some([&refs.remote, &refs.head]),
            _ => None,
        };
        let title = match ends {
            Some([Some(before), Some(after)]) => {
                format!("{subject} - {} ↔ {}", before.name, after.name)
            }
            Some(_) => subject.to_string(),
            None => format!("{} - {subject}", commit.get(..short).unwrap_or(&commit)),
        };
        Some(Span {
            root: self.root.clone()?,
            title,
            scheme: "scm-history-item",
            parts: vec![(commit, parent)],
            reveal: None,
        })
    }

    fn build(&mut self) {
        self.nodes = lanes::nodes(&self.commits, &self.look);
        self.fill();
    }

    pub(in crate::workbench) fn fill(&mut self) {
        let none = BTreeSet::new();
        // A search looks into closed folders, too.
        let closed = match self.wanted {
            Some(_) => &none,
            None => &self.closed,
        };
        let mut rows = rows(
            &self.nodes,
            &self.open,
            closed,
            &self.look.refs.repo,
            self.files_look,
        );
        if self.more() {
            rows.push(Row::new(self.nodes.len() - 1, Place::More, 0));
        }
        if let Some(query) = &self.wanted {
            rows = query.sift(rows, |row| row.depth, |row| self.names(row));
            for row in &mut rows {
                if let Place::Folder(path) = &row.place {
                    let key = (self.id(row).clone(), path.clone());
                    row.open = Some(!self.closed.contains(&key));
                }
            }
            let closed = |row: &Row| row.open == Some(false);
            rows = tree_find::fold(rows, |row| row.depth, closed);
        }
        self.rows = rows;
    }

    /// The texts of a row that a search looks at.
    pub(in crate::workbench) fn names(&self, row: &Row) -> tree_find::Names {
        match &row.place {
            Place::Commit => {
                let commit = &self.nodes[row.node].commit;
                vec![commit.subject.clone(), commit.author.clone()]
            }
            Place::Folder(_) => vec![row.names.clone()],
            Place::File(path) => vec![name(path)],
            Place::Note(_) | Place::More => vec![String::new()],
        }
    }
}

fn rows(
    nodes: &[Node],
    open: &BTreeMap<Arc<str>, Files>,
    closed: &BTreeSet<(Arc<str>, PathBuf)>,
    repo: &Path,
    look: FileLook,
) -> Vec<Row> {
    let mut rows = vec![];
    for (ix, node) in nodes.iter().enumerate() {
        let files = open.get(&node.commit.id);
        rows.push(Row {
            open: Some(files.is_some()),
            ..Row::new(ix, Place::Commit, 0)
        });
        let files = match files {
            None => continue,
            Some(Files::Loading { .. }) => {
                rows.push(Row::new(ix, Place::Note(say("Loading…").into()), 1));
                continue;
            }
            Some(Files::Failed(error)) => {
                rows.push(Row::new(ix, Place::Note(error.clone()), 1));
                continue;
            }
            Some(Files::Ready(files)) => files,
        };
        let items = files.iter().enumerate().map(|(ix, file)| Item {
            ix,
            path: &file.path,
            status: &file.status,
        });
        let closed = closed.iter().filter(|(id, _)| *id == node.commit.id);
        let closed = closed.map(|(_, path)| changes::Key::Folder(0, path.clone()));
        let files = changes::rows(repo, &[(0, items.collect())], look, &closed.collect());
        rows.extend(files.into_iter().filter_map(|file| {
            let place = match file.key {
                changes::Key::File(_, path) => Place::File(path),
                changes::Key::Folder(_, path) => Place::Folder(path),
                // The commit itself is above them.
                _ => return None,
            };
            Some(Row {
                open: file.open,
                item: file.item,
                names: file.names,
                ..Row::new(ix, place, file.depth)
            })
        }));
    }
    rows
}

impl Workbench {
    /// The graph belongs to the built-in Git, not to a provider.
    pub(in crate::workbench) fn shows_graph(&self) -> bool {
        match self.graph_repository() {
            Some(known) => !self.state_of(known).branch.is_empty(),
            None => self.scm.active.is_none() && !self.git.branch.is_empty(),
        }
    }

    fn graph_look(&self) -> (FileLook, bool, bool) {
        let text = |key| self.settings.get(key, "");
        let mode = self.graph.memory.mode;
        let mode = mode.unwrap_or_else(|| match text("scm.defaultViewMode").as_str() {
            Some("tree") => Mode::Tree,
            _ => Mode::List,
        });
        let look = FileLook {
            mode,
            sort: Sort::Path,
            compact: text("scm.compactFolders") != false,
        };
        (
            look,
            text("scm.graph.showIncomingChanges") != false,
            text("scm.graph.showOutgoingChanges") != false,
        )
    }

    /// Called for each frame, to notice another repository or setting.
    pub(in crate::workbench) fn sync_graph(&mut self, cx: &mut Context<Self>) {
        let visible = self.git_may_run() && self.shows_graph() && self.inner_open(Inner::Graph);
        let appears = visible && !self.graph.visible;
        self.graph.visible = visible;
        if !visible {
            return;
        }
        let (files, incoming, outgoing) = self.graph_look();
        if self.graph.root.as_deref() != Some(self.graph_root()) {
            let root = self.graph_root().to_owned();
            self.graph = Graph {
                memory: std::mem::take(&mut self.graph.memory),
                own: self.graph.own.take(),
                root: Some(root),
                visible,
                files_look: files,
                focus: self.graph.focus.clone(),
                wanted: self.graph.wanted.take(),
                ..Graph::new(cx)
            };
            (self.graph.look.incoming, self.graph.look.outgoing) = (incoming, outgoing);
            return self.look_at_graph(cx);
        }
        let look = &mut self.graph.look;
        if (look.incoming, look.outgoing) != (incoming, outgoing) {
            (look.incoming, look.outgoing) = (incoming, outgoing);
            self.graph.files_look = files;
            self.graph.build();
        } else if self.graph.files_look != files {
            self.graph.files_look = files;
            self.graph.fill();
        }
        if appears {
            self.look_at_graph(cx);
        }
    }

    /// See whether branches or tags have moved.
    pub(in crate::workbench) fn look_at_graph(&mut self, cx: &mut Context<Self>) {
        self.look_at_artifacts();
        let Some(root) = self.graph.root.clone() else {
            return;
        };
        if !self.graph.visible
            || self.graph.looking.is_some()
            || self.graph.loading.is_some()
            || !self.git_may_run()
        {
            return;
        }
        let load = cx.background_spawn(async move { Refs::load(&root) });
        self.graph.looking = Some(cx.spawn(async move |this, cx| {
            let refs = load.await;
            let _ = this.update(cx, |app, cx| {
                app.graph.looking = None;
                if !app.git_may_run() {
                    return;
                }
                match refs {
                    Ok(refs) => app.graph_moved(refs, cx),
                    Err(error) => {
                        app.graph.loaded = true;
                        app.graph.error = Some(format!("{error:#}"));
                        cx.notify();
                    }
                }
            });
        }));
    }

    fn graph_moved(&mut self, refs: Refs, cx: &mut Context<Self>) {
        let graph = &mut self.graph;
        if graph.loaded && graph.error.is_none() && graph.look.refs == refs {
            return;
        }
        let top = graph.scroll.0.borrow().base_handle.offset().y >= gpui::px(0.);
        // A commit or another branch starts at the top again. Names that
        // moved without it don't pull the rows away.
        if graph.loaded && !top && graph.look.refs.head == refs.head {
            if !std::mem::replace(&mut graph.outdated, true) {
                cx.notify();
            }
            return;
        }
        self.load_graph(refs, cx);
    }

    fn graph_page(&self) -> usize {
        let size = self.settings.get("scm.graph.pageSize", "").as_f64();
        size.map_or(50, |size| size.clamp(1., 1000.) as usize)
    }

    fn load_graph(&mut self, refs: Refs, cx: &mut Context<Self>) {
        self.git_api.cards.ask_again();
        let page = self.graph_page();
        let graph = &mut self.graph;
        let Some(root) = graph.root.clone() else {
            return;
        };
        let mut filter = graph.filter().clone();
        filter.settle(&refs);
        let shown = filter.names(&refs);
        graph.set_filter(filter);
        let from = shown.clone();
        let ends = (refs.head.as_ref().zip(refs.remote.as_ref()))
            .map(|(head, remote)| (head.commit.clone(), remote.commit.clone()));
        let load = cx.background_spawn(async move {
            let common = ends.and_then(|(one, other)| history::common(&root, &one, &other));
            anyhow::Ok((common, history::commits(&root, &from, 0, page)?))
        });
        graph.loading = Some(cx.spawn(async move |this, cx| {
            let loaded = load.await;
            let _ = this.update(cx, |app, cx| {
                let graph = &mut app.graph;
                (graph.loading, graph.loaded, graph.outdated) = (None, true, false);
                match loaded {
                    Ok((common, commits)) => {
                        graph.error = None;
                        graph.complete = commits.len() < page;
                        graph.commits = commits;
                        graph.look = Look {
                            refs,
                            shown,
                            common,
                            ..graph.look
                        };
                        graph.build();
                        graph.scroll.scroll_to_item(0, ScrollStrategy::Top);
                        app.reload_graph_files(cx);
                    }
                    Err(error) => graph.error = Some(format!("{error:#}")),
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// What a remote branch has changes with it, while commits stay the same.
    fn reload_graph_files(&mut self, cx: &mut Context<Self>) {
        let nodes: Vec<_> = (0..self.graph.nodes.len())
            .filter(|ix| !self.graph.nodes[*ix].real())
            .filter(|ix| {
                let id = &self.graph.nodes[*ix].commit.id;
                self.graph.open.contains_key(id)
            })
            .collect();
        for node in nodes {
            self.load_graph_files(node, cx);
        }
    }

    /// The next page, or all of them until the current commit.
    pub(in crate::workbench) fn more_commits(&mut self, to_head: bool, cx: &mut Context<Self>) {
        let page = self.graph_page();
        let graph = &mut self.graph;
        let Some(root) = graph.root.clone() else {
            return;
        };
        if graph.loading.is_some() || !graph.more() {
            return;
        }
        let head = graph.look.refs.head.as_ref().filter(|_| to_head);
        let head = head.map(|head| head.commit.clone());
        let page = if head.is_some() { page.max(500) } else { page };
        let (from, skip) = (graph.look.shown.clone(), graph.commits.len());
        let load = cx.background_spawn(async move {
            let mut all = vec![];
            loop {
                let next = history::commits(&root, &from, skip + all.len(), page)?;
                let complete = next.len() < page;
                let found = next
                    .iter()
                    .any(|commit| Some(&*commit.id) == head.as_deref());
                all.extend(next);
                if complete || found || head.is_none() {
                    return anyhow::Ok((all, complete));
                }
            }
        });
        graph.loading = Some(cx.spawn(async move |this, cx| {
            let loaded = load.await;
            let _ = this.update(cx, |app, cx| {
                let graph = &mut app.graph;
                graph.loading = None;
                match loaded {
                    Ok((commits, complete)) => {
                        graph.commits.extend(commits);
                        graph.complete = complete;
                        graph.build();
                        if to_head {
                            app.reveal_head(cx);
                        }
                    }
                    Err(error) => {
                        graph.complete = true;
                        graph.fill();
                        app.message("error", format!("{error:#}"), cx);
                    }
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn reveal_head(&mut self, cx: &mut Context<Self>) {
        let graph = &mut self.graph;
        let mut rows = graph.rows.iter();
        let head = rows
            .position(|row| row.place == Place::Commit && graph.nodes[row.node].kind == Kind::Head);
        match head {
            Some(row) => graph.select(row, ScrollStrategy::Center),
            None if graph.has_head() => self.more_commits(true, cx),
            None => {}
        }
        cx.notify();
    }

    fn load_graph_files(&mut self, node: usize, cx: &mut Context<Self>) {
        let graph = &mut self.graph;
        let (Some(root), Some(node)) = (graph.root.clone(), graph.nodes.get(node)) else {
            return;
        };
        let Some((commit, parent)) = graph.compared(node) else {
            return;
        };
        let id = node.commit.id.clone();
        let load =
            cx.background_spawn(async move { history::changed(&root, &commit, parent.as_deref()) });
        let key = id.clone();
        let task = cx.spawn(async move |this, cx| {
            let files = load.await;
            let _ = this.update(cx, |app, cx| {
                let graph = &mut app.graph;
                if let Some(slot) = graph.open.get_mut(&key) {
                    *slot = match files {
                        Ok(files) => Files::Ready(files),
                        Err(error) => Files::Failed(format!("{error:#}")),
                    };
                    graph.fill();
                    cx.notify();
                }
            });
        });
        graph.open.insert(id, Files::Loading { _load: task });
        graph.fill();
        cx.notify();
    }

    /// Open or close a commit or a folder.
    pub(in crate::workbench) fn turn_graph(&mut self, row: usize, cx: &mut Context<Self>) {
        let graph = &mut self.graph;
        let Some(found) = graph.rows.get(row) else {
            return;
        };
        let id = graph.id(found).clone();
        match &found.place {
            Place::Commit => {
                if graph.open.remove(&id).is_none() {
                    let node = found.node;
                    return self.load_graph_files(node, cx);
                }
            }
            Place::Folder(path) => {
                let key = (id, path.clone());
                if !graph.closed.remove(&key) {
                    graph.closed.insert(key);
                }
            }
            _ => return,
        }
        graph.fill();
        cx.notify();
    }

    /// A click leaves the keys in the list, Enter moves them to the editor.
    pub(in crate::workbench) fn open_graph_row(
        &mut self,
        row: usize,
        keeps_focus: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let graph = &mut self.graph;
        let Some(found) = graph.rows.get(row).cloned() else {
            return;
        };
        graph.selected = Some((graph.id(&found).clone(), found.place.clone()));
        w.focus(&graph.focus, cx);
        cx.notify();
        match found.place {
            Place::File(path) => {
                let node = &graph.nodes[found.node];
                let file = graph.files(found.node).get(found.item).cloned();
                let (Some(root), Some(file), Some((commit, parent))) =
                    (graph.root.clone(), file, graph.compared(node))
                else {
                    return;
                };
                if !self.require_git(cx) {
                    return;
                }
                let shown = root.clone();
                self.open_revision(
                    path,
                    keeps_focus,
                    move || history::revision(&root, &file, &commit, parent.as_deref()),
                    move |app| app.graph.root.as_ref() == Some(&shown),
                    w,
                    cx,
                );
            }
            Place::More => self.more_commits(false, cx),
            _ => self.turn_graph(row, cx),
        }
    }

    pub(in crate::workbench) fn graph_key(
        &mut self,
        event: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.picker.is_some()
            || !self.graph.focus.is_focused(w)
            || event.keystroke.modifiers.modified()
        {
            return false;
        }
        let key = event.keystroke.key.as_str();
        if self.graph.memory.closed && !self.view_locations.away(Inner::Graph) {
            let opens = matches!(key, "enter" | "space" | "right");
            self.graph.memory.closed = !opens;
            cx.notify();
            return opens;
        }
        let typing = self.seeks_in(list_commands::List::Graph);
        let stops = self.stops(list_commands::List::Graph);
        let graph = &mut self.graph;
        let current = graph.position();
        match key {
            "enter" => {
                if let Some(row) = current {
                    self.open_graph_row(row, false, w, cx);
                }
            }
            "up" | "down" | "pageup" | "pagedown" | "home" | "end" => {
                if let Some(row) = tree_find::step(stops, graph.rows.len(), current, key) {
                    graph.select(row, ScrollStrategy::Nearest);
                }
            }
            "space" if !typing => {
                if let Some(row) = current {
                    self.turn_graph(row, cx);
                }
            }
            "left" | "right" => {
                let Some(row) = current else {
                    return true;
                };
                let (open, depth) = (graph.rows[row].open, graph.rows[row].depth);
                let next = match (key, open) {
                    ("left", Some(true)) | ("right", Some(false)) => {
                        self.turn_graph(row, cx);
                        return true;
                    }
                    ("right", Some(true)) => Some(row + 1),
                    ("left", _) => (0..row).rev().find(|ix| graph.rows[*ix].depth < depth),
                    _ => None,
                };
                let next = next.filter(|next| {
                    let inside = graph.rows.get(*next).map(|next| next.depth > depth);
                    key == "left" || inside == Some(true)
                });
                if let Some(next) = next {
                    graph.select(next, ScrollStrategy::Nearest);
                }
            }
            _ => return self.type_to(list_commands::List::Graph, event, cx),
        }
        cx.notify();
        true
    }

    /// The commit of the selected row. Rows for what differs are none.
    pub(in crate::workbench) fn graph_commit(&self) -> Option<&Commit> {
        let row = &self.graph.rows[self.graph.position()?];
        let node = &self.graph.nodes[row.node];
        node.real().then_some(&node.commit)
    }

    pub(in crate::workbench) fn graph_command(
        &mut self,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if id == FOCUS {
            if !self.require_git(cx) {
                return;
            }
            if self.scm.active.is_some() && self.graph_repository().is_none() {
                self.select_provider(None, cx);
            }
            return self.present_view(Inner::Graph.view(), false, w, cx);
        }
        if !self.graph.visible {
            return;
        }
        match id {
            NAMES if !self.graph.nodes.is_empty() => {
                let menu = names::Menu::new(self.graph.filter(), self.graph.refs());
                self.pick(Picker::GraphNames(menu), w, cx);
            }
            REPOSITORY => {
                let repos = self.graph_repositories();
                if !repos.is_empty() {
                    self.pick(Picker::GraphRepository(repos), w, cx);
                }
            }
            FILE => {
                if let Some(row) = self.graph.position() {
                    self.open_graph_file(row, w, cx);
                }
            }
            CURRENT if self.graph.has_head() => self.reveal_head(cx),
            REFRESH => {
                // Read it again even if nothing moved.
                (self.graph.loaded, self.graph.loading) = (false, None);
                self.look_at_graph(cx);
            }
            VIEW => {
                if let Some(row) = self.graph.position() {
                    let node = self.graph.rows[row].node;
                    self.view_graph_changes(node, w, cx);
                }
            }
            LIST => self.graph.memory.mode = Some(Mode::List),
            TREE => self.graph.memory.mode = Some(Mode::Tree),
            COPY_ID | COPY_MESSAGE => {
                if let Some(commit) = self.graph_commit() {
                    let text = if id == COPY_ID {
                        commit.id.to_string()
                    } else {
                        commit.message.clone()
                    };
                    clipboard::put(gpui::ClipboardItem::new_string(text), cx);
                }
            }
            _ => {
                // The key of such a command is about the selected commit.
                if let (Some(id), Some(commit)) = (acts::known(id), self.graph_commit().cloned()) {
                    self.act_on_commit(id, commit, None, w, cx);
                }
            }
        }
        cx.notify();
    }

    /// Show all files of a commit, or of what differs, in one tab.
    pub(in crate::workbench) fn view_graph_changes(
        &mut self,
        node: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let node = self.graph.nodes.get(node);
        let short = self.git_number("commitShortHashLength").clamp(7, 64);
        if let Some(span) = node.and_then(|node| self.graph.span(node, short)) {
            self.view_span(span, w, cx);
        }
    }

    pub(in crate::workbench) fn choose_graph_names(
        &mut self,
        menu: &names::Menu,
        cx: &mut Context<Self>,
    ) {
        if let Some(filter) = menu.filter()
            && filter != *self.graph.filter()
        {
            self.graph.set_filter(filter);
            let refs = self.graph.look.refs.clone();
            self.load_graph(refs, cx);
        }
    }

    pub(in crate::workbench) fn drag_graph(&mut self, drag: Drag, y: f32, space: f32) {
        self.graph.memory.height = Some(drag.height(y, space));
    }

    pub(in crate::workbench) fn graph_facts(&self) -> Facts {
        let refs = self.graph.refs();
        Facts {
            count: self.graph.nodes.len().to_string(),
            tree: self.graph_look().0.mode == Mode::Tree,
            head: self.graph.has_head(),
            remote: refs.remote.is_some(),
            base: refs.base.is_some(),
        }
    }
}

/// What when-clauses can ask about the graph.
#[derive(Default)]
pub(in crate::workbench) struct Facts {
    count: String,
    tree: bool,
    head: bool,
    remote: bool,
    base: bool,
}

impl Facts {
    pub fn get(&self, key: &str) -> Option<&str> {
        let fact = match key {
            "scmHistoryItemCount" => return Some(&self.count),
            "scmHistoryViewMode" => return Some(if self.tree { "tree" } else { "list" }),
            "scmCurrentHistoryItemRefInFilter" => self.head,
            "scmCurrentHistoryItemRefHasRemote" => self.remote,
            "scmCurrentHistoryItemRefHasBase" => self.base,
            _ => return None,
        };
        Some(if fact { "true" } else { "false" })
    }
}

/// The edge above the graph follows the pointer.
#[derive(Clone, Copy)]
pub(in crate::workbench) struct Drag {
    pub height: f32,
    pub from: f32,
}

impl Drag {
    fn height(self, y: f32, space: f32) -> f32 {
        let most = (space - ABOVE).max(LEAST);
        (self.height + self.from - y).clamp(LEAST, most)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commits_show_their_files() {
        let commit = |id: &str| Commit {
            id: id.into(),
            subject: format!("About {id}"),
            ..Default::default()
        };
        let nodes = lanes::nodes(&[commit("a"), commit("b")], &Look::default());
        let repo = Path::new("repo");
        let file = |path: &str| Changed {
            status: "M".into(),
            path: repo.join(path),
            before: repo.join(path),
        };
        let files = vec![file("src/view/list.rs"), file("a.txt")];
        let mut open = BTreeMap::new();
        open.insert("a".into(), Files::Ready(files));
        open.insert("b".into(), Files::Failed("Gone".into()));
        let mut closed = BTreeSet::new();
        let shown = |closed: &BTreeSet<_>, mode| {
            let look = FileLook {
                mode,
                compact: true,
                ..Default::default()
            };
            let mut texts = vec![];
            for row in rows(&nodes, &open, closed, repo, look) {
                let text = match &row.place {
                    Place::Commit => nodes[row.node].commit.subject.clone(),
                    Place::Folder(_) => format!("{}/", row.names.replace('\\', "/")),
                    Place::File(path) => format!("{} {}", row.item, name(path)),
                    Place::Note(text) => text.clone(),
                    Place::More => "more".into(),
                };
                texts.push(format!("{}{text}", " ".repeat(row.depth)));
            }
            texts
        };
        let list = ["About a", " 1 a.txt", " 0 list.rs", "About b", " Gone"];
        assert_eq!(shown(&closed, Mode::List), list);
        let tree = [
            "About a",
            " src/view/",
            "  0 list.rs",
            " 1 a.txt",
            "About b",
            " Gone",
        ];
        assert_eq!(shown(&closed, Mode::Tree), tree);
        // A closed folder belongs to one commit.
        closed.insert(("b".into(), repo.join("src/view")));
        assert_eq!(shown(&closed, Mode::Tree), tree);
        closed.insert(("a".into(), repo.join("src/view")));
        let shut = ["About a", " src/view/", " 1 a.txt", "About b", " Gone"];
        assert_eq!(shown(&closed, Mode::Tree), shut);
    }

    #[test]
    fn an_edge_leaves_room_for_the_changes() {
        let drag = Drag {
            height: 200.,
            from: 400.,
        };
        assert_eq!(drag.height(350., 800.), 250.);
        assert_eq!(drag.height(900., 800.), LEAST);
        assert_eq!(drag.height(-900., 800.), 500.);
    }

    #[test]
    fn a_folder_remembers_its_graph() {
        let mut memory = Memory {
            closed: true,
            height: Some(120.),
            mode: Some(Mode::Tree),
            ..Default::default()
        };
        memory.filters.insert("one".into(), Filter::All);
        let saved = serde_json::to_string(&memory).unwrap();
        assert_eq!(serde_json::from_str::<Memory>(&saved).unwrap(), memory);
        assert_eq!(
            serde_json::from_str::<Memory>("{}").unwrap(),
            Memory::default()
        );
    }
}
