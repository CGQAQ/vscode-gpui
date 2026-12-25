//! The repositories of a window: those that Git knows, and what extensions
//! provide. Source Control shows one of them, that of the active editor unless
//! someone chooses another one.
use super::*;
use crate::workbench::locale::NativeMenu;
use crate::workspace::tree::{NameKey, name_key};
use changes::parts;
pub(in crate::workbench) use repository::discovery::Kind;
use repository::discovery::Place;
use serde::{Deserialize, Serialize};

pub(in crate::workbench) const FOCUS: &str = "workbench.scm.repositories.focus";
pub(in crate::workbench) const CHOOSE: &str = "scm.setActiveProvider";
pub(in crate::workbench) const SHELL: &str = "scm.openInIntegratedTerminal";
pub(in crate::workbench) const TERMINAL: &str = "scm.openInTerminal";
pub(in crate::workbench) const BY_TIME: &str =
    "workbench.scm.action.repositories.setSortKey.discoveryTime";
pub(in crate::workbench) const BY_NAME: &str = "workbench.scm.action.repositories.setSortKey.name";
pub(in crate::workbench) const BY_PATH: &str = "workbench.scm.action.repositories.setSortKey.path";

pub(in crate::workbench) fn handles(id: &str) -> bool {
    id == FOCUS || acts_inside(id)
}

/// The palette leaves these to the menus of the view.
pub(in crate::workbench) fn acts_inside(id: &str) -> bool {
    matches!(id, CHOOSE | SHELL | TERMINAL | BY_TIME | BY_NAME | BY_PATH)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::workbench) enum Order {
    /// As they were found, then what extensions added.
    #[default]
    DiscoveryTime,
    Name,
    Path,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(in crate::workbench) enum Id {
    Git(usize),
    Provider(usize),
}

#[derive(Clone, Debug, PartialEq)]
pub(in crate::workbench) struct Repo {
    pub id: Id,
    pub name: String,
    /// Who looks after it, such as Git.
    pub label: String,
    pub root: Option<PathBuf>,
    pub kind: Kind,
    /// The one that has this as a submodule or a worktree.
    pub parent: Option<PathBuf>,
    /// Whether it stands below its parent.
    pub inside: bool,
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

/// Submodules and worktrees follow their repository.
fn nest(repos: Vec<Repo>) -> Vec<Repo> {
    let mut children: Vec<(PathBuf, Repo)> = vec![];
    let mut tops = vec![];
    let roots: Vec<_> = repos.iter().filter_map(|repo| repo.root.clone()).collect();
    for repo in repos {
        let parent = repo.parent.clone();
        match parent.filter(|parent| roots.contains(parent) && repo.root.as_ref() != Some(parent)) {
            Some(parent) => children.push((parent, repo)),
            None => tops.push(repo),
        }
    }
    let mut all = vec![];
    for top in tops {
        let root = top.root.clone();
        all.push(top);
        // A submodule can have some of its own.
        let mut around = Vec::from_iter(root);
        while let Some(root) = around.pop() {
            let mut ix = 0;
            while ix < children.len() {
                if children[ix].0 != root {
                    ix += 1;
                    continue;
                }
                let (_, mut repo) = children.remove(ix);
                repo.inside = true;
                around.extend(repo.root.clone());
                all.push(repo);
            }
        }
    }
    all.extend(children.into_iter().map(|(_, repo)| repo));
    all
}

/// A repository that Git knows.
#[derive(Debug)]
pub(in crate::workbench) struct Known {
    pub id: usize,
    pub place: Place,
    /// What Git said last. For the one that is shown the window has it.
    pub git: Repository,
    pub count: u64,
}

pub(in crate::workbench) struct Repositories {
    /// The order that someone chose in the menu.
    pub order: Option<Order>,
    /// Someone chose the repository, so it does not follow the editor.
    pub pinned: bool,
    /// Those that are open, in the order in which they were found.
    pub all: Vec<Known>,
    pub shown: Option<usize>,
    pub finding: finding::Finding,
    followed: Option<PathBuf>,
    /// The row that the keys act on, and what it is below the repository.
    pub at: Option<Id>,
    pub part: Option<artifacts::Part>,
    pub artifacts: artifacts::Artifacts,
    pub focus: FocusHandle,
    pub focused: bool,
    /// Someone asked for the list, so one repository has it too.
    pub wanted: bool,
    pub scroll: UniformListScrollHandle,
}

impl Repositories {
    pub fn new(cx: &gpui::App) -> Self {
        Self {
            order: None,
            pinned: false,
            all: vec![],
            shown: None,
            finding: Default::default(),
            followed: None,
            at: None,
            part: None,
            artifacts: Default::default(),
            focus: cx.focus_handle().tab_stop(true),
            focused: false,
            wanted: false,
            scroll: UniformListScrollHandle::new(),
        }
    }

    pub fn get(&self, id: usize) -> Option<&Known> {
        self.all.iter().find(|known| known.id == id)
    }

    pub fn shown_root(&self) -> Option<&Path> {
        Some(&self.get(self.shown?)?.place.root)
    }

    /// The one that has this file, or this folder.
    pub fn around(&self, path: &Path) -> Option<&Known> {
        let around = self.all.iter();
        let around = around.filter(|known| path.starts_with(&known.place.root));
        around.max_by_key(|known| known.place.root.as_os_str().len())
    }

    /// Look at the active editor again.
    pub(super) fn follow_again(&mut self) {
        self.followed = None;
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

    pub(in crate::workbench) fn shown_repository(&self) -> Option<Id> {
        match self.scm.active {
            Some(handle) => Some(Id::Provider(handle)),
            None => self.repositories.shown.map(Id::Git),
        }
    }

    /// The root of the repository that has a file.
    pub(in crate::workbench) fn repository_of(&self, path: &Path) -> Option<&Path> {
        let known = self.repositories.around(path)?;
        Some(&known.place.root)
    }

    /// What Git said last about one of them.
    pub(in crate::workbench) fn state_of<'a>(&'a self, known: &'a Known) -> &'a Repository {
        match self.repositories.shown == Some(known.id) {
            true => &self.git,
            false => &known.git,
        }
    }

    /// A folder of the window can have a name of its own.
    pub(in crate::workbench) fn repository_name(&self, root: &Path) -> String {
        let mut folders = self.workspace.project.folders.iter();
        let named = folders.find(|folder| folder.path == root);
        named.map_or_else(|| name(root), |folder| folder.name.clone())
    }

    /// All repositories in the order of the list.
    pub(in crate::workbench) fn all_repositories(&self) -> Vec<Repo> {
        let mut repos = vec![];
        for known in &self.repositories.all {
            let is_shown = self.repositories.shown == Some(known.id);
            let place = &known.place;
            repos.push(Repo {
                id: Id::Git(known.id),
                name: self.repository_name(&place.root),
                label: "Git".into(),
                root: Some(place.root.clone()),
                kind: place.kind,
                parent: place.parent.clone(),
                inside: false,
                count: if is_shown {
                    self.own_count()
                } else {
                    known.count
                },
                note: String::new(),
            });
        }
        for (&handle, entry) in &self.scm.entries {
            let model = &entry.model;
            let own_name = || model.label.clone();
            repos.push(Repo {
                id: Id::Provider(handle),
                name: (model.root.as_deref())
                    .map_or_else(own_name, |root| self.repository_name(root)),
                label: model.label.clone(),
                root: model.root.clone(),
                kind: Kind::Repository,
                parent: None,
                inside: false,
                count: model.count,
                note: String::new(),
            });
        }
        sort(&mut repos, self.repository_order());
        let mut repos = nest(repos);
        add_notes(&mut repos);
        repos
    }

    /// The roots of all repositories of Git.
    pub(in crate::workbench) fn known_roots(&self) -> Vec<PathBuf> {
        let all = self.repositories.all.iter();
        all.map(|known| known.place.root.clone()).collect()
    }

    /// Changes in the repositories that Git does not show right now.
    pub(super) fn other_changes(&self) -> u64 {
        let all = self.repositories.all.iter();
        let other = all.filter(|known| self.repositories.shown != Some(known.id));
        other.map(|known| known.count).sum()
    }

    /// Called for each frame, to show the repository of the active editor.
    pub(in crate::workbench) fn sync_repositories(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.repositories.focused = self.list_has_keys(&self.repositories.focus, w);
        self.sync_message_field(w, cx);
        self.sync_together(w, cx);
        if !self.trust.trusted {
            return;
        }
        self.ask_about_places(w, cx);
        let file = self.changed_file().map(|(path, _)| path);
        if self.repositories.followed == file {
            return;
        }
        if let Some(file) = &file {
            self.look_beside(file, cx);
        }
        let alone = self.scm.active.is_none() || self.changes.together.on;
        let next = file
            .as_deref()
            .filter(|_| !self.repositories.pinned && alone)
            .and_then(|file| self.repositories.around(file))
            .map(|known| known.id);
        if let Some(next) = next.filter(|next| self.shown_repository() != Some(Id::Git(*next))) {
            // Try again in the next frame.
            if self.git_is_busy(cx) {
                return;
            }
            if self.scm.active.is_some() {
                self.select_provider(None, cx);
            }
            if self.repositories.shown != Some(next) {
                self.show_known(next, w, cx);
                self.refresh_git(cx);
            }
            cx.notify();
        }
        self.repositories.followed = file;
    }

    /// Leave the repository that is shown for another one.
    pub(super) fn show_known(&mut self, id: usize, w: &mut Window, cx: &mut Context<Self>) {
        self.git_task = None;
        self.git_diff = None;
        let count = self.own_count();
        let mut old = std::mem::take(&mut self.git);
        let shown = self.repositories.shown.replace(id);
        for known in &mut self.repositories.all {
            if Some(known.id) == shown {
                (known.git, known.count) = (std::mem::take(&mut old), count);
            }
        }
        for known in &mut self.repositories.all {
            if known.id == id {
                self.git = std::mem::take(&mut known.git);
            }
        }
        self.changes.forget(None);
        self.sync_message_field(w, cx);
    }

    pub(in crate::workbench) fn show_repository(
        &mut self,
        id: Id,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        (self.repositories.at, self.repositories.part) = (Some(id), None);
        self.add_to_choice(id);
        match id {
            Id::Provider(handle) => self.select_provider(Some(handle), cx),
            Id::Git(id) => {
                if self.scm.active.is_some() {
                    self.select_provider(None, cx);
                }
                if self.repositories.shown != Some(id) {
                    self.select_repository(id, w, cx);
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

    /// The row that the keys act on.
    fn repository_line(&self, repos: &[Repo], lines: &[artifacts::Line]) -> Option<usize> {
        let at = self.repositories.at.or(self.shown_repository());
        let find = |part: &Option<artifacts::Part>| {
            let mut all = lines.iter();
            all.position(|line| Some(repos[line.repo].id) == at && line.part == *part)
        };
        // A branch can be gone by now.
        find(&self.repositories.part).or_else(|| find(&None))
    }

    /// The number of rows, and the one that the keys act on.
    pub(in crate::workbench) fn repository_place(&self) -> (usize, Option<usize>) {
        let repos = self.all_repositories();
        let lines = self.repository_lines(&repos);
        (lines.len(), self.repository_line(&repos, &lines))
    }

    pub(in crate::workbench) fn repositories_key(
        &mut self,
        event: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let mods = event.keystroke.modifiers;
        // Ctrl+Shift+Enter is what a click with Ctrl does.
        let adds = self.changes.together.on
            && event.keystroke.key == "enter"
            && mods.secondary(cx)
            && mods.shift
            && !mods.alt;
        if self.picker.is_some()
            || !self.repositories.focus.is_focused(w)
            || mods.modified() && !adds
        {
            return false;
        }
        let repos = self.all_repositories();
        let lines = self.repository_lines(&repos);
        let current = self.repository_line(&repos, &lines);
        if adds {
            if let Some(ix) = current {
                let mods = gpui::Modifiers {
                    shift: false,
                    ..mods
                };
                self.choose_repository(repos[lines[ix].repo].id, mods, w, cx);
                w.focus(&self.repositories.focus, cx);
            }
            return true;
        }
        let depth = current.map_or(0, |ix| lines[ix].depth);
        let open = current.and_then(|ix| lines[ix].open);
        let next = match (event.keystroke.key.as_str(), current) {
            ("enter" | "space", Some(ix)) => {
                self.open_repository_line(repos[lines[ix].repo].id, &lines[ix], w, cx);
                None
            }
            ("left", Some(ix)) if open == Some(true) => {
                self.turn_line(repos[lines[ix].repo].id, &lines[ix], cx);
                None
            }
            ("right", Some(ix)) if open == Some(false) => {
                self.turn_line(repos[lines[ix].repo].id, &lines[ix], cx);
                None
            }
            ("left", Some(ix)) => (0..ix).rev().find(|ix| lines[*ix].depth < depth),
            ("right", Some(ix)) => {
                let below = lines.get(ix + 1).filter(|line| line.depth > depth);
                below.filter(|_| open.is_some()).map(|_| ix + 1)
            }
            ("enter" | "space" | "left" | "right", None) => None,
            (key @ ("up" | "down" | "pageup" | "pagedown" | "home" | "end"), _) => {
                tree_find::step(vec![], lines.len(), current, key)
            }
            _ => return false,
        };
        if let Some(ix) = next {
            self.repositories.at = Some(repos[lines[ix].repo].id);
            self.repositories.part = lines[ix].part.clone();
            let scroll = &self.repositories.scroll;
            scroll.scroll_to_item(ix, ScrollStrategy::Nearest);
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
            FOCUS => {
                self.repositories.wanted = true;
                self.present_view(Inner::Repositories.view(), false, w, cx);
            }
            CHOOSE => {
                if self.require_trust(cx) {
                    self.pick(Picker::ActiveRepository(self.all_repositories()), w, cx);
                }
            }
            SHELL | TERMINAL => {
                let at = self.repositories.at.or(self.shown_repository());
                let repos = self.all_repositories();
                let repo = repos.into_iter().find(|repo| Some(repo.id) == at);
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
        let menu = rows.into_iter().fold(menu, |menu, (title, own, id)| {
            menu.menu_with_check(title, order == own, Box::new(Cmd(id)))
        });
        self.selection_modes(menu)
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
            kind: Kind::Repository,
            parent: None,
            inside: false,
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
    fn submodules_stand_below_their_repository() {
        let mut repos = vec![
            repo(0, "web", Some("/b/web")),
            repo(1, "deep", Some("/a/api/lib/deep")),
            repo(2, "lib", Some("/a/api/lib")),
            repo(3, "api", Some("/a/api")),
            repo(4, "lost", Some("/c/lost")),
        ];
        repos[1].parent = Some("/a/api/lib".into());
        repos[2].parent = Some("/a/api".into());
        repos[4].parent = Some("/c".into());
        let repos = nest(repos);
        assert_eq!(ids(&repos), [0, 3, 2, 1, 4].map(Id::Provider));
        let inside: Vec<_> = repos.iter().map(|repo| repo.inside).collect();
        assert_eq!(inside, [false, false, true, true, false]);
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
