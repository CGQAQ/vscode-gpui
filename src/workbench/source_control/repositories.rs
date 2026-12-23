//! The repositories of a window: folders that are in Git, and what extensions
//! provide. Source Control shows one of them, that of the active editor unless
//! someone chooses another one.
use super::*;
use crate::workspace::tree::{NameKey, name_key};
use changes::parts;
use gpui_kit::component::native_menu::NativeMenu;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, time::Instant};

pub(in crate::workbench) const CHOOSE: &str = "scm.setActiveProvider";
pub(in crate::workbench) const SHELL: &str = "scm.openInIntegratedTerminal";
pub(in crate::workbench) const TERMINAL: &str = "scm.openInTerminal";
pub(in crate::workbench) const BY_TIME: &str =
    "workbench.scm.action.repositories.setSortKey.discoveryTime";
pub(in crate::workbench) const BY_NAME: &str = "workbench.scm.action.repositories.setSortKey.name";
pub(in crate::workbench) const BY_PATH: &str = "workbench.scm.action.repositories.setSortKey.path";

pub(in crate::workbench) fn handles(id: &str) -> bool {
    matches!(id, CHOOSE | SHELL | TERMINAL | BY_TIME | BY_NAME | BY_PATH)
}

/// Counting the changes in every folder takes a while.
const PAUSE: Duration = Duration::from_secs(20);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::workbench) enum Order {
    /// Folders as in the workspace, then what extensions added.
    #[default]
    DiscoveryTime,
    Name,
    Path,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::workbench) enum Id {
    Folder(usize),
    Provider(usize),
}

#[derive(Clone, Debug, PartialEq)]
pub(in crate::workbench) struct Repo {
    pub id: Id,
    pub name: String,
    /// Who looks after it, such as Git.
    pub label: String,
    pub root: Option<PathBuf>,
    pub count: u64,
    /// Tells it from another one with the same name.
    pub note: String,
}

impl Repo {
    pub fn title(&self) -> String {
        match &self.root {
            Some(root) => format!("{}: {}", self.label, root.display()),
            None => self.label.clone(),
        }
    }
}

fn sort(repos: &mut [Repo], order: Order) {
    let path = |repo: &Repo| -> Option<Vec<NameKey>> { repo.root.as_deref().map(parts) };
    match order {
        Order::DiscoveryTime => {}
        Order::Name => repos.sort_by_cached_key(|repo| (name_key(&repo.name), path(repo))),
        Order::Path => repos.sort_by_cached_key(|repo| (path(repo), name_key(&repo.name))),
    }
}

/// The end of a path, as long as it takes to tell it from the others.
fn shorten(path: &Path, others: &[&Path]) -> String {
    let names: Vec<_> = path.iter().collect();
    let ends_same = |count: usize| {
        let end: PathBuf = names[names.len() - count..].iter().collect();
        others.iter().any(|other| other.ends_with(&end))
    };
    let count = (1..names.len()).find(|count| !ends_same(*count));
    let Some(count) = count.filter(|count| count + 1 < names.len()) else {
        return path.to_string_lossy().into_owned();
    };
    let end: PathBuf = names[names.len() - count..].iter().collect();
    format!("…{}{}", std::path::MAIN_SEPARATOR, end.display())
}

fn add_notes(repos: &mut [Repo]) {
    let all: Vec<_> = repos
        .iter()
        .filter_map(|repo| Some((repo.name.clone(), repo.root.clone()?)))
        .collect();
    for repo in repos {
        let Some(root) = &repo.root else { continue };
        let same_root = all.iter().filter(|(_, other)| other == root).count() > 1;
        let others = all
            .iter()
            .filter(|(name, other)| *name == repo.name && other != root);
        let others: Vec<_> = others.filter_map(|(_, other)| other.parent()).collect();
        repo.note = if same_root {
            repo.label.clone()
        } else if others.is_empty() {
            String::new()
        } else {
            shorten(root.parent().unwrap_or(root), &others)
        };
    }
}

pub(in crate::workbench) struct Repositories {
    /// The order that someone chose in the menu.
    pub order: Option<Order>,
    /// Someone chose the repository, so it does not follow the editor.
    pub pinned: bool,
    /// Folders that are in Git, with the number of their changes.
    found: BTreeMap<PathBuf, u64>,
    looked: Option<Instant>,
    task: Option<Task<()>>,
    followed: Option<PathBuf>,
    /// The row that the keys act on.
    pub at: Option<Id>,
    pub focus: FocusHandle,
    pub focused: bool,
    pub scroll: gpui::ScrollHandle,
}

impl Repositories {
    pub fn new(cx: &gpui::App) -> Self {
        Self {
            order: None,
            pinned: false,
            found: BTreeMap::new(),
            looked: None,
            task: None,
            followed: None,
            at: None,
            focus: cx.focus_handle().tab_stop(true),
            focused: false,
            scroll: gpui::ScrollHandle::new(),
        }
    }

    /// Look for repositories without a pause.
    pub fn look_again(&mut self) {
        self.looked = None;
        self.task = None;
    }

    /// The folders of the window changed.
    pub fn forget(&mut self) {
        self.found.clear();
        self.looked = None;
        self.task = None;
        self.followed = None;
        self.at = None;
    }
}

impl Workbench {
    pub(in crate::workbench) fn repository_order(&self) -> Order {
        self.repositories.order.unwrap_or_else(|| {
            match self.settings.get("scm.repositories.sortOrder", "").as_str() {
                Some("name") => Order::Name,
                Some("path") => Order::Path,
                _ => Order::DiscoveryTime,
            }
        })
    }

    pub(in crate::workbench) fn shown_repository(&self) -> Id {
        match self.scm.active {
            Some(handle) => Id::Provider(handle),
            None => Id::Folder(self.git_folders.selected),
        }
    }

    /// All repositories. The folder that Git shows is always one of them.
    pub(in crate::workbench) fn all_repositories(&self) -> Vec<Repo> {
        let folders = &self.workspace.project.folders;
        let known = &self.repositories.found;
        let mut repos = vec![];
        for (ix, folder) in folders.iter().enumerate() {
            let selected = ix == self.git_folders.selected;
            let Some(count) = (if selected {
                Some(self.own_count())
            } else {
                known.get(&folder.path).copied()
            }) else {
                continue;
            };
            repos.push(Repo {
                id: Id::Folder(ix),
                name: folder.name.clone(),
                label: "Git".into(),
                root: Some(folder.path.clone()),
                count,
                note: String::new(),
            });
        }
        for (&handle, entry) in &self.scm.entries {
            let model = &entry.model;
            let folder = |root: &PathBuf| {
                let named = folders.iter().find(|folder| folder.path == *root);
                named.map_or_else(|| name(root), |folder| folder.name.clone())
            };
            repos.push(Repo {
                id: Id::Provider(handle),
                name: (model.root.as_ref()).map_or_else(|| model.label.clone(), folder),
                label: model.label.clone(),
                root: model.root.clone(),
                count: model.count,
                note: String::new(),
            });
        }
        sort(&mut repos, self.repository_order());
        add_notes(&mut repos);
        repos
    }

    /// The folders that are in Git, as far as someone has looked.
    pub(super) fn known_folders(&self) -> Vec<PathBuf> {
        let mut all: BTreeSet<_> = self.repositories.found.keys().cloned().collect();
        if !self.git.branch.is_empty() {
            all.insert(self.git_root().to_owned());
        }
        all.into_iter().collect()
    }

    /// Changes in the folders that Git does not show right now.
    pub(super) fn other_changes(&self) -> u64 {
        let known = self.repositories.found.iter();
        let other = known.filter(|(root, _)| root.as_path() != self.git_root());
        other.map(|(_, count)| count).sum()
    }

    /// Find the folders that are in Git, and count their changes.
    pub(super) fn find_repositories(&mut self, cx: &mut Context<Self>) {
        let known = &self.repositories;
        if self.workspace.project.folders.len() < 2
            || known.task.is_some()
            || known.looked.is_some_and(|at| at.elapsed() < PAUSE)
        {
            return;
        }
        let project = self.workspace.project.clone();
        let shown = self.git_root().to_owned();
        let folders = project.folders.iter();
        let rules: Vec<_> = folders.map(|folder| self.counting(&folder.path)).collect();
        let enabled: Vec<_> = (project.folders.iter())
            .map(|folder| self.git_enabled(&folder.path))
            .collect();
        let load = cx.background_spawn(async move {
            let folders = Repository::candidates(&project).into_iter();
            let folders = folders.filter(|ix| enabled[*ix]);
            let count = |ix: usize| {
                let root = project.folders[ix].path.clone();
                // This one is counted all the time.
                let count = if root == shown {
                    0
                } else {
                    rules[ix].count(&Repository::load(&root).changes)
                };
                (root, count)
            };
            folders.map(count).collect::<BTreeMap<_, _>>()
        });
        self.repositories.task = Some(cx.spawn(async move |this, cx| {
            let found = load.await;
            let _ = this.update(cx, |app, cx| {
                app.repositories.task = None;
                app.repositories.looked = Some(Instant::now());
                if app.trust.trusted && app.repositories.found != found {
                    app.repositories.found = found;
                    cx.notify();
                }
            });
        }));
    }

    /// Called for each frame, to show the repository of the active editor.
    pub(in crate::workbench) fn sync_repositories(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.repositories.focused = self.repositories.focus.is_focused(w);
        let project = &self.workspace.project;
        if project.folders.len() < 2
            || !self.trust.trusted
            || self.scm.active.is_some()
            || self.repositories.looked.is_none()
        {
            return;
        }
        let file = self.changed_file().map(|(path, _)| path);
        let known = |folder: &Path| self.repositories.found.contains_key(folder);
        let mut next = None;
        if !self.repositories.pinned && self.repositories.followed != file {
            let folder = file.as_deref().and_then(|file| project.folder(file));
            next = folder.filter(|folder| known(&folder.path));
        }
        let shown = project.folders.get(self.git_folders.selected);
        if next.is_none() && !shown.is_some_and(|folder| known(&folder.path)) {
            next = project.folders.iter().find(|folder| known(&folder.path));
        }
        let next = next.map(|folder| folder.path.clone());
        if let Some(next) = next.filter(|next| next != self.git_root()) {
            // Try again in the next frame.
            if self.git_is_busy(cx) {
                return;
            }
            let mut folders = self.workspace.project.folders.iter();
            if let Some(ix) = folders.position(|folder| folder.path == next) {
                self.show_folder(ix, w, cx);
                self.refresh_git(cx);
                cx.notify();
            }
        }
        self.repositories.followed = file;
    }

    pub(super) fn note_changes(&mut self) {
        let root = self.git_root().to_owned();
        let own = self.own_count();
        if let Some(count) = self.repositories.found.get_mut(&root) {
            *count = own;
        }
    }

    pub(in crate::workbench) fn show_repository(
        &mut self,
        id: Id,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.repositories.at = Some(id);
        match id {
            Id::Provider(handle) => self.select_provider(Some(handle), cx),
            Id::Folder(ix) => {
                if self.scm.active.is_some() {
                    self.select_provider(None, cx);
                }
                if ix != self.git_folders.selected {
                    self.select_repository(ix, w, cx);
                }
            }
        }
        cx.notify();
    }

    /// Choose the repository to show, or none to follow the editor.
    pub(in crate::workbench) fn pin_repository(
        &mut self,
        id: Option<Id>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.repositories.pinned = id.is_some();
        self.repositories.followed = None;
        match id {
            Some(id) => self.show_repository(id, w, cx),
            None if self.scm.active.is_some() => self.select_provider(None, cx),
            None => {}
        }
        cx.notify();
    }

    pub(in crate::workbench) fn repositories_key(
        &mut self,
        event: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.picker.is_some()
            || !self.repositories.focus.is_focused(w)
            || event.keystroke.modifiers.modified()
        {
            return false;
        }
        let repos = self.all_repositories();
        let at = self.repositories.at.unwrap_or(self.shown_repository());
        let current = repos.iter().position(|repo| repo.id == at);
        match event.keystroke.key.as_str() {
            "enter" | "space" => {
                if let Some(ix) = current {
                    self.show_repository(repos[ix].id, w, cx);
                    w.focus(&self.repositories.focus, cx);
                }
            }
            key @ ("up" | "down" | "home" | "end") => {
                if let Some(ix) = tree_find::step(vec![], repos.len(), current, key) {
                    self.repositories.at = Some(repos[ix].id);
                    self.repositories.scroll.scroll_to_item(ix);
                }
            }
            _ => return false,
        }
        cx.notify();
        true
    }

    pub(in crate::workbench) fn repositories_command(
        &mut self,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match id {
            CHOOSE => {
                if self.require_trust(cx) {
                    self.pick(Picker::ActiveRepository(self.all_repositories()), w, cx);
                }
            }
            SHELL | TERMINAL => {
                let at = self.repositories.at.unwrap_or(self.shown_repository());
                let repos = self.all_repositories();
                let repo = repos.into_iter().find(|repo| repo.id == at);
                let Some(root) = repo.and_then(|repo| repo.root) else {
                    return;
                };
                if id == SHELL {
                    self.shell_at(&root, w, cx);
                } else {
                    self.external_shell(Some(root), cx);
                }
            }
            BY_TIME => self.repositories.order = Some(Order::DiscoveryTime),
            BY_NAME => self.repositories.order = Some(Order::Name),
            BY_PATH => self.repositories.order = Some(Order::Path),
            _ => {}
        }
        cx.notify();
    }

    pub(in crate::workbench) fn sort_repositories(&self, menu: NativeMenu) -> NativeMenu {
        let order = self.repository_order();
        let rows = [
            ("Sort by Discovery Time", Order::DiscoveryTime, BY_TIME),
            ("Sort by Name", Order::Name, BY_NAME),
            ("Sort by Path", Order::Path, BY_PATH),
        ];
        rows.into_iter().fold(menu, |menu, (title, own, id)| {
            menu.menu_with_check(title, order == own, Box::new(Cmd(id)))
        })
    }

    pub(in crate::workbench) fn repository_context(&self) -> (String, &'static str) {
        let order = match self.repository_order() {
            Order::DiscoveryTime => "discoveryTime",
            Order::Name => "name",
            Order::Path => "path",
        };
        (self.all_repositories().len().to_string(), order)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repo(id: usize, name: &str, root: Option<&str>) -> Repo {
        Repo {
            id: Id::Provider(id),
            name: name.into(),
            label: "Git".into(),
            root: root.map(PathBuf::from),
            count: 0,
            note: String::new(),
        }
    }

    fn ids(repos: &[Repo]) -> Vec<Id> {
        repos.iter().map(|repo| repo.id).collect()
    }

    #[test]
    fn repositories_have_three_orders() {
        let mut repos = vec![
            repo(0, "web", Some("/b/web")),
            repo(1, "Notes", None),
            repo(2, "api10", Some("/c/api10")),
            repo(3, "api9", Some("/c/api9")),
            repo(4, "web", Some("/a/web")),
        ];
        let expected = |all: [usize; 5]| all.map(Id::Provider).to_vec();
        sort(&mut repos, Order::DiscoveryTime);
        assert_eq!(ids(&repos), expected([0, 1, 2, 3, 4]));
        sort(&mut repos, Order::Name);
        assert_eq!(ids(&repos), expected([3, 2, 1, 4, 0]));
        sort(&mut repos, Order::Path);
        assert_eq!(ids(&repos), expected([1, 4, 0, 3, 2]));
    }

    #[test]
    fn names_that_are_there_twice_get_a_note() {
        let mut repos = vec![
            repo(0, "web", Some("/a/web")),
            repo(1, "web", Some("/b/web")),
            repo(2, "api", Some("/a/api")),
            repo(3, "api", Some("/a/api")),
            repo(4, "one", Some("/a/one")),
            repo(5, "one", None),
        ];
        repos[3].label = "Other".into();
        add_notes(&mut repos);
        let notes: Vec<_> = repos.iter().map(|repo| repo.note.as_str()).collect();
        assert_eq!(notes, ["/a", "/b", "Git", "Other", "", ""]);
        let short = |path, other| shorten(Path::new(path), &[Path::new(other)]).replace('\\', "/");
        assert_eq!(short("/work/one", "/work/two"), "…/one");
        assert_eq!(short("/work/one/src", "/work/two/src"), "…/one/src");
        assert_eq!(short("/one/src", "/two/src"), "/one/src");
        assert_eq!(
            repos[3].title(),
            format!("Other: {}", Path::new("/a/api").display())
        );
        assert_eq!(repos[5].title(), "Git");
    }

    #[test]
    fn a_session_keeps_the_order() {
        let text = serde_json::to_string(&Order::DiscoveryTime).unwrap();
        assert_eq!(text, "\"discoveryTime\"");
        assert!(BY_TIME.ends_with("discoveryTime"));
    }
}
