//! One Timeline follows the visible Explorer. Never mix a late provider page
//! or a background Git read into a newer file or workspace.
pub(super) mod actions;
mod compare;
pub(super) mod git;
pub(super) mod sources;
use super::*;
pub(super) use compare::COMPARE;
use custom::compared::is_binary;
use explorer::sections::Section;
use media::{compare::Versions, pair::Origin};
use source_control::{Repository, Revision};
use std::cmp::Reverse;
use view_locations::Inner;

const PAGE: usize = 50;
/// The height of a row, and the fewest rows that a page has if the view
/// decides how many there are.
const ROW: f32 = 22.;
const LEAST: usize = 20;
const ON_SCROLL: &str = "timeline.pageOnScroll";
const MAX_COMMITS: usize = 2000;

#[derive(Clone, PartialEq, Eq)]
enum Target {
    File(PathBuf),
    Workspace,
}

pub(super) enum Row {
    Provider(host::TimelineItem),
    Commit(Revision),
    /// It is in no commit yet.
    Open(git::Open),
    Local(local_history::Entry),
}

/// Finds a row again when the rows around it changed.
#[derive(PartialEq)]
enum Id {
    Provider(u64),
    Commit(String),
    Open(bool),
    Local(String),
}

impl Row {
    pub fn timestamp(&self) -> i64 {
        match self {
            Self::Commit(c) => c.timestamp,
            Self::Open(open) => open.time,
            Self::Provider(p) => p.timestamp,
            Self::Local(entry) => entry.time,
        }
    }

    /// What it is called in the list.
    pub fn title(&self) -> &str {
        match self {
            Self::Commit(c) => &c.subject,
            Self::Open(open) => open.title(),
            Self::Provider(p) => &p.label,
            Self::Local(entry) => entry.label(),
        }
    }

    fn id(&self) -> Id {
        match self {
            Self::Commit(c) => Id::Commit(c.hash.clone()),
            Self::Open(open) => Id::Open(open.change.staged),
            Self::Provider(p) => Id::Provider(p.key),
            Self::Local(entry) => Id::Local(entry.id()),
        }
    }
}

pub(super) struct Timeline {
    target: Option<Target>,
    id: u64,
    host: bool,
    /// Git only tells about folders that the user trusts.
    trusted: bool,
    git_task: Option<Task<()>>,
    /// Whether commits have the date when somebody wrote them.
    authored: bool,
    /// What another entry can be compared with, and its file.
    pub chosen: Option<(PathBuf, compare::Version)>,
    /// What a row of an extension is compared with as soon as its text is
    /// there.
    awaited: Option<compare::Awaited>,
    /// Which local entries are shown, or being read.
    local: Option<u64>,
    local_task: Option<Task<()>>,
    limit: usize,
    git_more: bool,
    provider_more: bool,
    /// How far back the commits go, and the rows of extensions, if there are more.
    git_until: Option<i64>,
    provider_until: Option<i64>,
    excluded: sources::Excluded,
    /// The sources of extensions, with their titles.
    providers: Vec<(String, String)>,
    /// Whether an extension has a timeline of the workspace.
    pub has_workspace: bool,
    loading: bool,
    pinned: Option<Target>,
    page: usize,
    /// The version whose last row was drawn.
    at_end: Option<u64>,
    pub version: u64,
    pub rows: Vec<Row>,
    /// Rows that wait for the ones between them, or are left out.
    waiting: Vec<Row>,
    /// What rows need to have, while a search hides the others.
    wanted: Option<tree_find::Query>,
    pub scroll: UniformListScrollHandle,
    pub selection: actions::Selection,
    pub menus: Option<Box<host::TimelineMenus>>,
    context: Option<actions::MenuContext>,
    #[cfg(feature = "smoke")]
    pub action_points: BTreeMap<String, gpui::Point<gpui::Pixels>>,
    pub focus: FocusHandle,
    #[cfg(feature = "smoke")]
    pub bounds: Vec<gpui::Bounds<gpui::Pixels>>,
}

fn fitting(height: f32, scrolls: bool) -> usize {
    let rows = height / ROW + if scrolls { 1. } else { -1. };
    (rows as usize).clamp(LEAST, MAX_COMMITS)
}

impl Timeline {
    pub fn new(cx: &gpui::App) -> Self {
        Self {
            target: None,
            id: 0,
            host: false,
            trusted: false,
            version: 0,
            git_task: None,
            authored: false,
            chosen: None,
            awaited: None,
            local: None,
            local_task: None,
            limit: PAGE,
            git_more: false,
            provider_more: false,
            git_until: None,
            provider_until: None,
            excluded: Default::default(),
            providers: Vec::new(),
            has_workspace: false,
            loading: false,
            pinned: None,
            page: PAGE,
            at_end: None,
            rows: Vec::new(),
            waiting: Vec::new(),
            wanted: None,
            scroll: UniformListScrollHandle::new(),
            selection: Default::default(),
            menus: None,
            context: None,
            #[cfg(feature = "smoke")]
            action_points: BTreeMap::new(),
            focus: cx.focus_handle().tab_stop(true),
            #[cfg(feature = "smoke")]
            bounds: Vec::new(),
        }
    }

    pub fn path(&self) -> Option<&Path> {
        match &self.target {
            Some(Target::File(path)) => Some(path),
            _ => None,
        }
    }

    pub fn label(&self) -> Option<String> {
        let target = self.target.as_ref()?;
        Some(match target {
            Target::File(path) => name(path),
            Target::Workspace => "Workspace".into(),
        })
    }

    pub fn workspace(&self) -> bool {
        self.target == Some(Target::Workspace)
    }

    pub fn pinned(&self) -> bool {
        self.pinned.is_some()
    }

    pub fn loading(&self) -> bool {
        self.loading || self.git_task.is_some()
    }

    /// Whether entries of local history can still come.
    pub fn reads_history(&self) -> bool {
        self.local_task.is_some()
    }

    pub fn more(&self) -> bool {
        self.git_more && self.shows_git() || self.provider_more
    }

    /// Replace rows. The others stay selected.
    fn change(&mut self, change: impl FnOnce(&mut Vec<Row>)) {
        let before = self.rows.iter().map(Row::id).collect::<Vec<_>>();
        self.rows.append(&mut self.waiting);
        change(&mut self.rows);
        self.version += 1;
        self.rows.sort_by_key(|r| Reverse(r.timestamp()));
        let rows = std::mem::take(&mut self.rows).into_iter();
        (self.waiting, self.rows) = rows.partition(|row| self.waits(row));
        let place = |&ix: &usize| {
            let id = before.get(ix)?;
            self.rows.iter().position(|row| row.id() == *id)
        };
        self.selection = self.selection.map(place);
    }

    pub fn look_for(&mut self, wanted: Option<tree_find::Query>) {
        if self.wanted != wanted {
            self.wanted = wanted;
            self.change(|_| ());
        }
    }

    pub fn of_workspace(&self) -> bool {
        self.target == Some(Target::Workspace)
    }

    /// How many rows fill the view. With the next ones at its end, one more
    /// keeps their row out of sight, and otherwise there is room for it.
    fn fitting(&self, scrolls: bool) -> usize {
        let shown = self.scroll.0.borrow().last_item_size;
        fitting(
            shown.map_or(0., |shown| f32::from(shown.item.height)),
            scrolls,
        )
    }

    pub fn receive(&mut self, page: host::TimelinePage) {
        if self.id != page.id || self.target.is_none() || !self.host {
            return;
        }
        self.menus = page.menus;
        self.loading = page.loading;
        self.provider_more = page.more;
        self.provider_until = page.until;
        self.providers = page.sources;
        self.has_workspace = page.workspace;
        self.change(|rows| {
            rows.retain(|row| !matches!(row, Row::Provider(_)));
            rows.extend(page.items.into_iter().map(Row::Provider));
        });
    }

    /// Whether the last row shows for the first time since rows came.
    pub fn reaches_end(&mut self) -> bool {
        self.at_end.replace(self.version) != Some(self.version) && self.more()
    }

    pub fn has(&self, entry: &local_history::Entry) -> bool {
        self.position(entry).is_some()
    }

    fn position(&self, entry: &local_history::Entry) -> Option<usize> {
        self.rows
            .iter()
            .position(|row| matches!(row, Row::Local(other) if other.same(entry)))
    }

    pub fn reveal(&self, entry: &local_history::Entry) {
        if let Some(index) = self.position(entry) {
            self.scroll.scroll_to_item(index, ScrollStrategy::Nearest);
        }
    }
}

impl Workbench {
    fn timeline_target(&self) -> Option<Target> {
        if !self.section_open(Section::Timeline) {
            return None;
        }
        if let Some(target) = &self.timeline.pinned {
            return Some(target.clone());
        }
        let path = match self.front_tab()? {
            Tab::Diff(diff, _) => diff.timeline_path.as_deref(),
            Tab::Images(pair) => pair.origin.timeline.as_deref(),
            Tab::Virtual(doc) => doc.history.as_ref().map(|s| s.entry.path.as_path()),
            tab => tab.decoration_path(),
        }?;
        Some(Target::File(path.to_owned()))
    }

    pub(super) fn sync_timeline(&mut self, cx: &mut Context<Self>) {
        let target = self.timeline_target();
        let (host, trusted) = (self.host.is_some(), self.git_may_run());
        let state = &mut self.timeline;
        let is_same = state.target == target && state.host == host && state.trusted == trusted;
        if is_same {
            self.sync_open_changes();
            if self.timeline.authored != self.shows_authored() {
                self.load_file_history(cx);
            }
            if self.timeline.local != Some(self.local_history.revision.get()) {
                self.load_local_history(cx);
            }
            return;
        }
        if target.is_some() {
            self.read_excluded();
        }
        let scrolls = self.settings.get(ON_SCROLL, "") != false;
        let fitting = self.timeline.fitting(scrolls);
        let state = &mut self.timeline;
        state.id += 1;
        state.version += 1;
        state.host = host;
        state.trusted = trusted;
        state.target = target;
        state.rows.clear();
        state.waiting.clear();
        state.scroll = UniformListScrollHandle::new();
        state.selection = Default::default();
        state.context = None;
        state.menus = None;
        state.git_task = None;
        state.local = None;
        state.local_task = None;
        state.at_end = None;
        state.page = self
            .settings
            .at(state.path(), "timeline.pageSize", "")
            .as_u64()
            .map_or(fitting, |size| size.clamp(1, MAX_COMMITS as u64) as usize);
        state.limit = state.page;
        state.git_more = false;
        state.provider_more = false;
        state.git_until = None;
        state.provider_until = None;
        state.loading = host && state.target.is_some();
        let observe = json!({"type":"timeline", "op":"observe", "id":state.id,
            "path":state.path(), "pageSize":state.page, "pinned":state.pinned(), "excluded":state.excluded, "forWorkspace":matches!(state.target, Some(Target::Workspace))});
        self.send(observe);
        self.load_file_history(cx);
        self.load_local_history(cx);
        self.sync_open_changes();
    }

    /// Which of its two dates a commit shows.
    fn shows_authored(&self) -> bool {
        let path = self.timeline.path();
        let root = path.and_then(|path| self.repository_of(path));
        *self.settings.at(root, "git.timeline.date", "") == "authored"
    }

    fn load_local_history(&mut self, cx: &mut Context<Self>) {
        let revision = self.local_history.revision.get();
        self.timeline.local = Some(revision);
        let Some(path) = self.timeline.path().map(Path::to_owned) else {
            return;
        };
        let store = self.history_for(&path).ok();
        let id = self.timeline.id;
        self.timeline.local_task = Some(cx.spawn(async move |this, cx| {
            let read = async move { store.and_then(|store| store.entries(&path).ok()) };
            let entries = cx.background_spawn(read).await;
            let _ = this.update(cx, |app, cx| {
                if app.timeline.id != id || app.timeline.local != Some(revision) {
                    return;
                }
                let mut entries = entries.unwrap_or_default();
                entries.retain(|entry| app.history_visible(entry));
                app.timeline.local_task = None;
                app.timeline.change(|rows| {
                    rows.retain(|row| !matches!(row, Row::Local(_)));
                    rows.extend(entries.into_iter().map(Row::Local));
                });
                cx.notify();
            });
        }));
    }

    fn load_file_history(&mut self, cx: &mut Context<Self>) {
        let Some(path) = self.timeline.path().map(Path::to_owned) else {
            return;
        };
        let authored = self.shows_authored();
        self.timeline.authored = authored;
        if self.workspace.project.folder(&path).is_none() && self.repository_of(&path).is_none() {
            return;
        }
        if !self.git_may_run() || !self.require_git(cx) {
            return;
        }
        let root = self.repository_of(&path).map(Path::to_owned);
        let Some(root) = root.filter(|root| self.git_enabled(root)) else {
            self.timeline.git_task = None;
            self.timeline.git_more = false;
            self.timeline.git_until = None;
            self.timeline
                .change(|rows| rows.retain(|row| !matches!(row, Row::Commit(_) | Row::Open(_))));
            return;
        };
        let id = self.timeline.id;
        let limit = self.timeline.limit;
        self.timeline.git_task = Some(cx.spawn(async move |this, cx| {
            // Avoid spawning Git for every tab while cycling through files.
            cx.background_executor()
                .timer(Duration::from_millis(140))
                .await;
            let mut history = cx
                .background_spawn(async move {
                    Repository::timeline(&root, &path, limit + 1, authored).unwrap_or_default()
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                if app.timeline.id != id || !app.git_may_run() {
                    return;
                }
                let state = &mut app.timeline;
                state.git_task = None;
                state.git_more = history.len() > limit && limit < MAX_COMMITS;
                history.truncate(limit);
                let last = history.last().map(|commit| commit.timestamp);
                state.git_until = last.filter(|_| state.git_more);
                state.change(|rows| {
                    rows.retain(|row| !matches!(row, Row::Commit(_)));
                    rows.extend(history.into_iter().map(Row::Commit));
                });
                cx.notify();
            });
        }));
    }

    pub(super) fn timeline_command(
        &mut self,
        id: &str,
        path: Option<PathBuf>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match id {
            "files.openTimeline" => self.timeline.pinned = path.map(Target::File),
            "timeline.showWorkspaceTimeline" => self.timeline.pinned = Some(Target::Workspace),
            "timeline.toggleFollowActiveEditor" => {
                self.timeline.pinned = if self.timeline.pinned() {
                    None
                } else {
                    self.timeline.target.clone()
                }
            }
            "timeline.focus" | "timeline.refresh" => {}
            _ => return,
        }
        self.open_section(Section::Timeline, w, cx);
        self.sync_timeline(cx);
        if self.timeline.target.is_none() {
            self.message("info", "Open a local file to see its Timeline.", cx);
            return;
        }
        w.focus(&self.timeline.focus, cx);
        if id == "timeline.refresh" {
            self.refresh_timeline(false, cx);
        }
    }

    /// The last row can be seen, so the next ones come by themselves.
    pub(super) fn timeline_end_shown(&mut self, cx: &mut Context<Self>) {
        let state = &mut self.timeline;
        if state.reaches_end() && self.settings.at(self.timeline.path(), ON_SCROLL, "") != false {
            self.refresh_timeline(true, cx);
        }
    }

    pub(super) fn refresh_timeline(&mut self, more: bool, cx: &mut Context<Self>) {
        if self.timeline.target.is_none() || self.timeline_target() != self.timeline.target {
            return;
        }
        if !more || self.timeline.provider_more {
            self.timeline.provider_more = false;
            self.timeline.loading = self.host.is_some();
            self.send(json!({"type":"timeline", "op":if more {"more"} else {"refresh"}, "id":self.timeline.id}));
        }
        if !more || self.timeline.git_more {
            self.timeline.git_more = false;
            if more {
                self.timeline.limit = (self.timeline.limit + self.timeline.page).min(MAX_COMMITS);
            }
            self.load_file_history(cx);
        }
        cx.notify();
    }

    pub(super) fn open_timeline_item(
        &mut self,
        version: u64,
        index: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if version != self.timeline.version || self.timeline_target() != self.timeline.target {
            return;
        }
        let Some(row) = self.timeline.rows.get(index) else {
            return;
        };
        w.focus(&self.timeline.focus, cx);
        self.timeline.selection.select(index, false, false);
        cx.notify();
        let revision = match row {
            Row::Provider(item) => {
                if let Some(action) = item.action {
                    self.send(json!({"type":"timeline","op":"open","id":self.timeline.id,"action":action}));
                }
                return;
            }
            Row::Commit(revision) => revision.clone(),
            Row::Open(open) => {
                let change = open.change.clone();
                return self.open_open_change(change, w, cx);
            }
            Row::Local(entry) => {
                let entry = entry.clone();
                return self.open_history(entry, local_history::With::File, false, w, cx);
            }
        };
        let Some(path) = self.timeline.path().map(Path::to_owned) else {
            return;
        };
        if !self.require_git(cx) {
            return;
        }
        let id = self.timeline.id;
        self.open_revision(
            path,
            false,
            move || Ok(revision),
            move |app| app.timeline.id == id && app.timeline_target() == app.timeline.target,
            w,
            cx,
        );
    }

    pub(super) fn open_revision(
        &mut self,
        path: PathBuf,
        keeps_focus: bool,
        load: impl FnOnce() -> anyhow::Result<Revision> + Send + 'static,
        current: impl FnOnce(&Self) -> bool + 'static,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let fallback = self.comparison_encoding(&path);
        let rules = self.diff_rules(&path);
        let pictures = self.compares_images(&path);
        let editors = self.page_editors(&path);
        let model = cx.background_spawn(async move {
            let revision = load()?;
            if pictures || editors.usual.is_some() {
                let sources = revision.pictures()?;
                return anyhow::Ok((revision, Err((sources, editors.usual))));
            }
            match revision.compare_as(fallback) {
                Err(error) if editors.binary.is_some() && is_binary(&error) => {
                    let sources = revision.pictures()?;
                    Ok((revision, Err((sources, editors.binary))))
                }
                texts => {
                    let (a, b) = texts?;
                    Ok((revision, Ok(diff::Prepared::with(a, b, rules))))
                }
            }
        });
        self.git_diff = Some(cx.spawn_in(w, async move |this, cx| {
            let result = model.await;
            let _ = this.update_here(cx, |app, w, cx| {
                if !app.git_may_run() || !current(app) {
                    return;
                }
                match result {
                    Ok((revision, versions)) => {
                        let (old_path, new_path) = revision.paths();
                        let label = if old_path != new_path {
                            format!("{} → {}", name(&old_path), name(&new_path))
                        } else {
                            name(&new_path)
                        };
                        let title = format!("{label} ({})", &revision.hash[..8]);
                        let parent = revision.parent.as_deref().unwrap_or("empty");
                        let (Some(before), Some(after)) = (
                            compare::commit_uri(&old_path, parent),
                            compare::commit_uri(&new_path, &revision.hash),
                        ) else {
                            return;
                        };
                        let prepared = match versions {
                            Ok(prepared) => prepared,
                            Err((sources, editor)) => {
                                let versions = Versions {
                                    title,
                                    addresses: [before, after],
                                    sources,
                                    origin: Origin {
                                        timeline: Some(path),
                                        ..Default::default()
                                    },
                                };
                                app.show_versions(versions, editor, Default::default(), w, cx);
                                return;
                            }
                        };
                        let mut editor = diff::DiffEditor::new(title, before, after, prepared);
                        editor.timeline_path = Some(path);
                        let placement = host::Placement {
                            preserve_focus: keeps_focus,
                            ..Default::default()
                        };
                        app.show_diff(editor, placement, w, cx);
                    }
                    Err(error) => app.message("error", format!("{} • {error:#}", name(&path)), cx),
                }
            });
        }));
    }

    pub(super) fn timeline_key(
        &mut self,
        event: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.timeline.focus.is_focused(w) {
            return;
        }
        let open = self.section_open(Section::Timeline);
        let list = list_commands::List::Timeline;
        let stops = self.stops(list);
        let state = &mut self.timeline;
        match event.keystroke.key.as_str() {
            "left" | "right" if self.view_locations.away(Inner::Timeline) => return,
            "left" => self.sections.collapse(Section::Timeline, true),
            "right" => self.sections.collapse(Section::Timeline, false),
            "enter" if !open => self.sections.collapse(Section::Timeline, false),
            "enter" => {
                if let Some(index) = state.selection.focus {
                    let version = state.version;
                    self.open_timeline_item(version, index, w, cx);
                }
            }
            key @ ("home" | "end" | "up" | "down" | "pageup" | "pagedown") => {
                let (count, at) = (state.rows.len(), state.selection.focus);
                let Some(index) = tree_find::step(stops, count, at, key) else {
                    return;
                };
                state
                    .selection
                    .select(index, false, event.keystroke.modifiers.shift);
                state.scroll.scroll_to_item(index, ScrollStrategy::Nearest);
            }
            _ if open && self.type_to(list, event, cx) => {}
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_fills_the_view_or_has_twenty_rows() {
        assert_eq!([0., 300.].map(|height| fitting(height, true)), [20, 20]);
        assert_eq!(fitting(22. * 40., true), 41);
        assert_eq!(fitting(22. * 40.9, false), 39);
    }
}
