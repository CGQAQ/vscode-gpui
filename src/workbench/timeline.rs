//! One Timeline follows the visible Explorer. Never mix a late provider page
//! or a background Git read into a newer file or workspace.
pub(super) mod actions;
use super::*;
use source_control::{Repository, Revision};
use std::cmp::Reverse;

const PAGE: usize = 50;
const MAX_COMMITS: usize = 2000;

#[derive(Clone, PartialEq, Eq)]
enum Target {
    File(PathBuf),
    Workspace,
}

pub(super) enum Row {
    Provider(host::TimelineItem),
    Commit(Revision),
}

impl Row {
    pub fn timestamp(&self) -> i64 {
        match self {
            Self::Commit(c) => c.timestamp,
            Self::Provider(p) => p.timestamp,
        }
    }
}

pub(super) struct Timeline {
    target: Option<Target>,
    id: u64,
    host: bool,
    git_task: Option<Task<()>>,
    limit: usize,
    git_more: bool,
    provider_more: bool,
    loading: bool,
    explicit: bool,
    pinned: Option<Target>,
    page: usize,
    at_end: bool,
    pub collapsed: bool,
    pub version: u64,
    pub rows: Vec<Row>,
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

impl Timeline {
    pub fn new(cx: &gpui::App) -> Self {
        Self {
            target: None,
            id: 0,
            host: false,
            version: 0,
            git_task: None,
            limit: PAGE,
            git_more: false,
            provider_more: false,
            loading: false,
            explicit: false,
            pinned: None,
            page: PAGE,
            at_end: false,
            collapsed: false,
            rows: Vec::new(),
            scroll: UniformListScrollHandle::new(),
            selection: Default::default(),
            menus: None,
            context: None,
            #[cfg(feature = "smoke")]
            action_points: BTreeMap::new(),
            focus: cx.focus_handle(),
            #[cfg(feature = "smoke")]
            bounds: Vec::new(),
        }
    }

    fn path(&self) -> Option<&Path> {
        match &self.target {
            Some(Target::File(path)) => Some(path),
            _ => None,
        }
    }

    pub fn label(&self) -> Option<String> {
        if self.target.is_none() || (!self.explicit && self.rows.is_empty() && !self.more()) {
            return None;
        }
        Some(self.path().map(name).unwrap_or_else(|| "Workspace".into()))
    }

    pub fn pinned(&self) -> bool {
        self.pinned.is_some()
    }

    pub fn loading(&self) -> bool {
        self.loading || self.git_task.is_some()
    }

    pub fn more(&self) -> bool {
        self.git_more || self.provider_more
    }

    fn changed(&mut self) {
        self.version += 1;
        self.selection = Default::default();
        self.rows.sort_by_key(|r| Reverse(r.timestamp()));
    }

    pub fn receive(
        &mut self,
        id: u64,
        loading: bool,
        more: bool,
        items: Vec<host::TimelineItem>,
        menus: Option<Box<host::TimelineMenus>>,
    ) {
        if self.id != id || self.target.is_none() || !self.host {
            return;
        }
        self.menus = menus;
        self.loading = loading;
        self.provider_more = more;
        self.rows.retain(|row| matches!(row, Row::Commit(_)));
        self.rows.extend(items.into_iter().map(Row::Provider));
        self.changed();
    }
}

impl Workbench {
    fn timeline_target(&self) -> Option<Target> {
        if !self.sidebar_visible || self.sidebar != Sidebar::Explorer || !self.trust.trusted {
            return None;
        }
        if let Some(target) = &self.timeline.pinned {
            return Some(target.clone());
        }
        let path = match self.tabs.get(self.active)? {
            Tab::Diff(diff, _) => diff.timeline_path.as_deref(),
            tab => tab.decoration_path(),
        }?;
        Some(Target::File(path.to_owned()))
    }

    pub(super) fn sync_timeline(&mut self, cx: &mut Context<Self>) {
        let target = self.timeline_target();
        let host = self.host.is_some();
        let state = &mut self.timeline;
        if state.target == target && state.host == host {
            let end = state.scroll.is_scrolled_to_end() == Some(true);
            let load = end && !state.at_end && !state.collapsed && state.more();
            state.at_end = end;
            if load && self.settings.at(state.path(), "timeline.pageOnScroll", "") != false {
                self.refresh_timeline(true, cx);
            }
            return;
        }
        state.id += 1;
        state.version += 1;
        state.explicit = state.pinned();
        state.host = host;
        state.target = target;
        state.rows.clear();
        state.scroll = UniformListScrollHandle::new();
        state.selection = Default::default();
        state.context = None;
        state.menus = None;
        state.git_task = None;
        state.at_end = false;
        state.page = self
            .settings
            .at(state.path(), "timeline.pageSize", "")
            .as_u64()
            .unwrap_or(PAGE as u64)
            .clamp(1, MAX_COMMITS as u64) as usize;
        state.limit = state.page;
        state.git_more = false;
        state.provider_more = false;
        state.loading = host && state.target.is_some();
        let observe = json!({"type":"timeline", "op":"observe", "id":state.id,
            "path":state.path(), "pageSize":state.page, "pinned":state.pinned(), "forWorkspace":matches!(state.target, Some(Target::Workspace))});
        self.send(observe);
        self.load_file_history(cx);
    }

    fn load_file_history(&mut self, cx: &mut Context<Self>) {
        let Some(path) = self.timeline.path().map(Path::to_owned) else {
            return;
        };
        let Some(folder) = self.workspace.project.folder(&path) else {
            return;
        };
        let root = folder.path.clone();
        if !self.require_trust(cx) {
            return;
        }
        let id = self.timeline.id;
        let limit = self.timeline.limit;
        self.timeline.git_task = Some(cx.spawn(async move |this, cx| {
            // Avoid spawning Git for every tab while cycling through files.
            cx.background_executor()
                .timer(Duration::from_millis(140))
                .await;
            let mut history = cx
                .background_spawn(async move {
                    Repository::timeline(&root, &path, limit + 1).unwrap_or_default()
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                let state = &mut app.timeline;
                if state.id != id || !app.trust.trusted {
                    return;
                }
                state.git_task = None;
                state.git_more = history.len() > limit && limit < MAX_COMMITS;
                history.truncate(limit);
                state.rows.retain(|row| matches!(row, Row::Provider(_)));
                state.rows.extend(history.into_iter().map(Row::Commit));
                state.changed();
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
        if !self.require_trust(cx) {
            return;
        }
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
        self.show_side(Sidebar::Explorer, w, cx);
        self.sync_timeline(cx);
        if self.timeline.target.is_none() {
            self.message("info", "Open a local file to see its Timeline.", cx);
            return;
        }
        self.timeline.collapsed = false;
        self.timeline.explicit = true;
        w.focus(&self.timeline.focus, cx);
        if id == "timeline.refresh" {
            self.refresh_timeline(false, cx);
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
        };
        let Some(path) = self.timeline.path().map(Path::to_owned) else {
            return;
        };
        if !self.require_trust(cx) {
            return;
        }
        let id = self.timeline.id;
        self.open_revision(
            path,
            move || Ok(revision),
            move |app| app.timeline.id == id && app.timeline_target() == app.timeline.target,
            w,
            cx,
        );
    }

    pub(super) fn open_revision(
        &mut self,
        path: PathBuf,
        load: impl FnOnce() -> anyhow::Result<Revision> + Send + 'static,
        current: impl FnOnce(&Self) -> bool + 'static,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let fallback = self.comparison_encoding(&path);
        let model = cx.background_spawn(async move {
            let revision = load()?;
            let (a, b) = revision.compare_as(fallback)?;
            anyhow::Ok((revision, diff::Prepared::new(a, b)))
        });
        self.git_diff = Some(cx.spawn_in(w, async move |this, cx| {
            let result = model.await;
            let _ = this.update_in(cx, |app, w, cx| {
                if !app.trust.trusted || !current(app) {
                    return;
                }
                match result {
                    Ok((revision, prepared)) => {
                        let (old_path, new_path) = revision.paths();
                        let label = if old_path != new_path {
                            format!("{} → {}", name(&old_path), name(&new_path))
                        } else {
                            name(&new_path)
                        };
                        let title = format!("{label} ({})", &revision.hash[..8]);
                        let resource = |file: &Path, hash: &str| {
                            let uri = url::Url::from_file_path(file).ok()?;
                            Some(format!(
                                "{}?{}",
                                uri.as_str().replacen("file:", "code-gpui-commit:", 1),
                                hash
                            ))
                        };
                        let (Some(before), Some(after)) = (
                            resource(&old_path, revision.parent.as_deref().unwrap_or("empty")),
                            resource(&new_path, &revision.hash),
                        ) else {
                            return;
                        };

                        let mut editor = diff::DiffEditor::new(title, before, after, prepared);
                        editor.timeline_path = Some(path);
                        app.show_diff(editor, Default::default(), w, cx);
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
        if !self.timeline.focus.is_focused(w) || self.timeline.label().is_none() {
            return;
        }
        let state = &mut self.timeline;
        let last = state.rows.len().saturating_sub(1);
        match event.keystroke.key.as_str() {
            "left" => state.collapsed = true,
            "right" => state.collapsed = false,
            "enter" if state.collapsed => state.collapsed = false,
            "enter" => {
                if let Some(index) = state.selection.focus {
                    let version = state.version;
                    self.open_timeline_item(version, index, w, cx);
                }
            }
            "home" | "end" | "up" | "down" if !state.rows.is_empty() => {
                state.collapsed = false;
                let index = match event.keystroke.key.as_str() {
                    "home" => 0,
                    "end" => last,
                    "up" => state.selection.focus.unwrap_or(0).saturating_sub(1),
                    _ => state.selection.focus.map_or(0, |x| (x + 1).min(last)),
                };
                state
                    .selection
                    .select(index, false, event.keystroke.modifiers.shift);
                state.scroll.scroll_to_item(index, ScrollStrategy::Nearest);
            }
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }
}
