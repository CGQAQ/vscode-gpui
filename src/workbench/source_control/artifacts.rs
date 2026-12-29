//! The branches, stashes, tags and worktrees below a repository in the list,
//! if `scm.repositories.explorer` is on.
mod actions;
use super::*;
use crate::workbench::locale::say;
use crate::{
    remote,
    workspace::tree::{NameKey, name_key},
};
pub(in crate::workbench) use actions::handles;
use ground::{ahead, files};
use ref_rows::Look;
use repositories::{Id, Repo};
use repository::{
    refs::{Kind, Ref, Stash},
    tool::{Failure, Tool},
    worktrees::Worktree,
};
use serde::{Deserialize, Serialize};
use std::{
    cmp::Ordering,
    collections::{BTreeMap, BTreeSet, HashMap},
    time::SystemTime,
};

pub(in crate::workbench) const SETTING: &str = "scm.repositories.explorer";

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub(in crate::workbench) enum Group {
    Branches,
    Stashes,
    Tags,
    Worktrees,
}

impl Group {
    const ALL: [Self; 4] = [Self::Branches, Self::Stashes, Self::Tags, Self::Worktrees];

    pub fn title(self) -> &'static str {
        match self {
            Self::Branches => say("Branches"),
            Self::Stashes => say("Stashes"),
            Self::Tags => say("Tags"),
            Self::Worktrees => say("Worktrees"),
        }
    }

    /// A slash in a name makes a folder.
    fn has_folders(self) -> bool {
        matches!(self, Self::Branches | Self::Tags)
    }
}

/// A row below a repository.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub(in crate::workbench) enum Part {
    Group(Group),
    /// Its name ends with a slash.
    Folder(Group, String),
    Item(Group, String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::workbench) enum What {
    Ref(Ref),
    Stash(Stash),
    Tree(Worktree),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::workbench) struct Item {
    /// Finds it again after others have come or gone.
    pub id: String,
    pub name: String,
    pub what: What,
}

/// When the files of Git have changed that say what there is.
type Stamp = Vec<(PathBuf, Option<SystemTime>)>;

#[derive(Default)]
struct Shelf {
    stamp: Stamp,
    groups: BTreeMap<Group, Vec<Item>>,
}

#[derive(Default)]
pub(in crate::workbench) struct Artifacts {
    shelves: HashMap<usize, Shelf>,
    /// Something may have happened to them.
    look: bool,
    task: Option<Task<()>>,
}

/// One row of the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::workbench) struct Line {
    /// Which of the repositories.
    pub repo: usize,
    /// Nothing for the row of the repository itself.
    pub part: Option<Part>,
    pub depth: usize,
    pub open: Option<bool>,
    pub name: String,
    /// Which of the items of its group.
    pub item: Option<usize>,
}

/// Folders come first, by name. The rest stays as it is, the newest on top.
fn by_folder(a: &str, b: &str) -> Ordering {
    let folders = |name: &str| -> Option<Vec<(NameKey, String)>> {
        let (folders, _) = name.rsplit_once('/')?;
        let folders = folders.split('/');
        Some(folders.map(|name| (name_key(name), name.into())).collect())
    };
    match (folders(a), folders(b)) {
        (None, None) => Ordering::Equal,
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (Some(a), Some(b)) => {
            let mut both = a.iter().zip(&b).map(|(a, b)| a.cmp(b));
            let differs = both.find(|order| order.is_ne());
            differs.unwrap_or_else(|| b.len().cmp(&a.len()))
        }
    }
}

impl Item {
    fn of_ref(item: Ref) -> Self {
        let place = match item.kind {
            Kind::Tag => "refs/tags",
            _ => "refs/heads",
        };
        Self {
            id: format!("{place}/{}", item.name),
            name: item.name.clone(),
            what: What::Ref(item),
        }
    }

    fn time(&self) -> i64 {
        match &self.what {
            What::Ref(item) => item.time,
            What::Stash(stash) => stash.time,
            What::Tree(_) => 0,
        }
    }

    pub fn commit(&self) -> &str {
        match &self.what {
            What::Ref(item) => &item.commit,
            What::Stash(stash) => &stash.commit,
            What::Tree(tree) => &tree.commit,
        }
    }

    /// The branch that it is, or that it came from.
    pub fn branch(&self) -> Option<&str> {
        let name = match &self.what {
            What::Ref(item) => &item.name,
            What::Stash(stash) => &stash.branch,
            What::Tree(tree) => tree.branch.strip_prefix("refs/heads/")?,
        };
        (!name.is_empty()).then_some(name)
    }

    pub fn about(&self, look: &Look) -> String {
        let short = |commit: &str| look.short(commit).to_owned();
        match &self.what {
            What::Ref(item) => ref_rows::joined(&[short(&item.commit), item.subject.clone()]),
            What::Stash(stash) => stash.branch.clone(),
            What::Tree(tree) => ref_rows::joined(&[
                self.branch().unwrap_or("detached").into(),
                short(&tree.commit),
                tree.subject.clone(),
            ]),
        }
    }

    /// How old it is, and whether that says the same as the row above.
    pub fn age(&self, above: Option<&Self>, now: i64) -> Option<(String, bool)> {
        let age = |item: &Self| ages::from_now(now, item.time(), false, false);
        let text = |item: &Self| (item.time() > 0).then(|| age(item));
        let folder = |item: &Self| {
            item.id
                .rsplit_once('/')
                .map(|(folder, _)| folder.to_owned())
        };
        let own = text(self)?;
        let same = above.is_some_and(|above| {
            let is_ref = matches!(self.what, What::Ref(_));
            text(above).as_ref() == Some(&own) && (!is_ref || folder(above) == folder(self))
        });
        Some((own, same))
    }
}

fn read_group(git: &Tool, group: Group) -> std::result::Result<Vec<Item>, Failure> {
    Ok(match group {
        Group::Branches | Group::Tags => {
            let place = match group {
                Group::Tags => "refs/tags",
                _ => "refs/heads",
            };
            let refs = git.refs_in("--sort=-creatordate", &[place])?;
            let mut items: Vec<_> = refs.into_iter().map(Item::of_ref).collect();
            items.sort_by(|a, b| by_folder(&a.name, &b.name));
            items
        }
        Group::Stashes => {
            let new = |stash: Stash| Item {
                id: stash.commit.clone(),
                name: stash.text.clone(),
                what: What::Stash(stash),
            };
            git.stashes()?.into_iter().map(new).collect()
        }
        Group::Worktrees => {
            let new = |tree: Worktree| Item {
                id: remote::full_label(&tree.path),
                name: tree.name(),
                what: What::Tree(tree),
            };
            let mut trees = git.worktrees()?;
            trees.sort_by_cached_key(|tree| (!tree.main, name_key(&tree.name())));
            trees.into_iter().map(new).collect()
        }
    })
}

/// Git writes a new file for each branch or tag that moves, so the folders tell
/// whether something has happened. Looking at them is much faster than Git.
fn stamp(own: &Path) -> Stamp {
    let common = files::read_to_string(own.join("commondir"));
    let common = common.map_or_else(|_| own.to_owned(), |path: String| ground::typed(own, &path));
    let time = |path: &Path| files::metadata(path).ok()?.modified().ok();
    let mut all = vec![];
    let mut folders = ["refs/heads", "refs/tags", "worktrees"]
        .map(|name| common.join(name))
        .to_vec();
    while let Some(folder) = folders.pop() {
        let entries = files::read_dir(&folder).into_iter().flatten();
        let inside = entries.filter(|entry| entry.is_dir());
        if folder
            .parent()
            .is_some_and(|parent| parent.ends_with("worktrees"))
        {
            all.push(folder.join("HEAD"));
        } else {
            folders.extend(inside.map(|entry| entry.path().to_owned()));
        }
        all.push(folder);
    }
    let files = [
        "HEAD",
        "packed-refs",
        "logs/refs/stash",
        "reftable/tables.list",
    ];
    all.extend(files.map(|name| common.join(name)));
    all.sort();
    all.into_iter()
        .map(|path| (time(&path), path))
        .map(|(time, path)| (path, time))
        .collect()
}

/// Read what is open. Groups that are known stay if nothing has happened.
fn read(root: &Path, old: &Stamp, mut known: Vec<Group>, open: &[Group]) -> Read {
    let stamp = ahead::reading("artifacts", root, || {
        let own = Repository::blame_directory(root).unwrap_or_else(|| root.join(".git"));
        stamp(&own)
    });
    let moved = *old != stamp;
    if moved {
        known.clear();
    }
    let git = Tool::new(root);
    let new = open.iter().filter(|group| !known.contains(group));
    // What can't be read looks empty, as in VS Code.
    let items = |group| read_group(git.as_ref().ok()?, group).ok();
    let groups = new.map(|group| (*group, items(*group).unwrap_or_default()));
    Read {
        groups: groups.collect(),
        stamp,
        moved,
    }
}

struct Read {
    stamp: Stamp,
    moved: bool,
    groups: Vec<(Group, Vec<Item>)>,
}

/// The rows that are open. Nothing stands for a repository itself.
pub(super) type Open = BTreeSet<(PathBuf, Option<Part>)>;

impl repositories::Repositories {
    /// A single repository shows its groups until somebody closes it.
    fn is_open(&self, root: &Path, part: Option<&Part>) -> bool {
        match &self.finding.memory.open {
            Some(open) => open.contains(&(root.to_owned(), part.cloned())),
            None => part.is_none() && self.all.len() == 1,
        }
    }

    fn turn(&mut self, root: PathBuf, part: Option<Part>) {
        let first = (self.all.len() == 1).then(|| (root.clone(), None));
        let open = &mut self.finding.memory.open;
        let open = open.get_or_insert_with(|| first.into_iter().collect());
        let row = (root, part);
        if !open.remove(&row) {
            open.insert(row);
        }
    }
}

impl Artifacts {
    pub fn items(&self, repo: usize, group: Group) -> Option<&[Item]> {
        let shelf = self.shelves.get(&repo)?;
        shelf.groups.get(&group).map(Vec::as_slice)
    }
}

/// The rows of the names in a folder, and in the folders inside it.
fn fill(
    lines: &mut Vec<Line>,
    group: Group,
    items: &[(usize, &Item)],
    folder: &str,
    depth: usize,
    is_open: &impl Fn(&Part) -> bool,
) {
    let mut rest = items;
    while let Some((ix, item)) = rest.first() {
        let tail = &item.name[folder.len()..];
        let next = tail.split_once('/').filter(|_| group.has_folders());
        let Some((next, _)) = next else {
            lines.push(Line {
                repo: 0,
                part: Some(Part::Item(group, item.id.clone())),
                depth,
                open: None,
                name: tail.into(),
                item: Some(*ix),
            });
            rest = &rest[1..];
            continue;
        };
        let mut path = format!("{folder}{next}/");
        let inside = rest
            .iter()
            .take_while(|(_, item)| item.name.starts_with(&path));
        let (inside, others) = rest.split_at(inside.count());
        // A folder with nothing but another folder shares its row.
        while let Some((next, _)) = item.name[path.len()..].split_once('/') {
            let longer = format!("{path}{next}/");
            if !inside
                .iter()
                .all(|(_, item)| item.name.starts_with(&longer))
            {
                break;
            }
            path = longer;
        }
        let part = Part::Folder(group, path.clone());
        let open = is_open(&part);
        lines.push(Line {
            repo: 0,
            part: Some(part),
            depth,
            open: Some(open),
            name: path[folder.len()..path.len() - 1].into(),
            item: None,
        });
        if open {
            fill(lines, group, inside, &path, depth + 1, is_open);
        }
        rest = others;
    }
}

impl Workbench {
    pub(in crate::workbench) fn shows_artifacts(&self) -> bool {
        *self.settings.get(SETTING, "") == true && !self.chooses_several()
    }

    /// The rows of the list, with what is open in it.
    pub(in crate::workbench) fn repository_lines(&self, repos: &[Repo]) -> Vec<Line> {
        let (shows, known) = (self.shows_artifacts(), &self.repositories);
        let mut lines = vec![];
        for (ix, repo) in repos.iter().enumerate() {
            let own = match (repo.id, &repo.root) {
                (Id::Git(id), Some(root)) if shows => Some((id, root)),
                _ => None,
            };
            let open = own.map(|(_, root)| known.is_open(root, None));
            let start = lines.len();
            lines.push(Line {
                repo: ix,
                part: None,
                depth: repo.inside.into(),
                open,
                name: repo.name.clone(),
                item: None,
            });
            let Some((id, root)) = own.filter(|_| open == Some(true)) else {
                continue;
            };
            let is_open = |part: &Part| known.is_open(root, Some(part));
            let depth = usize::from(repo.inside) + 1;
            for group in Group::ALL {
                let part = Part::Group(group);
                let open = is_open(&part);
                lines.push(Line {
                    repo: ix,
                    part: Some(part),
                    depth,
                    open: Some(open),
                    name: group.title().into(),
                    item: None,
                });
                if open {
                    let items = known.artifacts.items(id, group).unwrap_or_default();
                    let items: Vec<_> = items.iter().enumerate().collect();
                    fill(&mut lines, group, &items, "", depth + 1, &is_open);
                }
            }
            lines[start..].iter_mut().for_each(|line| line.repo = ix);
        }
        lines
    }

    /// Click on a row. The changes are those of its repository.
    pub(in crate::workbench) fn choose_artifact(
        &mut self,
        repo: usize,
        part: Part,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_repository(Id::Git(repo), w, cx);
        self.repositories.part = Some(part);
        w.focus(&self.repositories.focus, cx);
    }

    /// Open or close a row.
    pub(in crate::workbench) fn turn_artifact(
        &mut self,
        repo: usize,
        part: Option<Part>,
        cx: &mut Context<Self>,
    ) {
        let root = self
            .repositories
            .get(repo)
            .map(|known| known.place.root.clone());
        if let Some(root) = root {
            self.repositories.turn(root, part);
            cx.notify();
        }
    }

    /// Enter, or Space.
    pub(super) fn open_repository_line(
        &mut self,
        id: Id,
        line: &Line,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (Id::Git(repo), Some(part)) = (id, &line.part) else {
            self.choose_repository(id, Default::default(), w, cx);
            return w.focus(&self.repositories.focus, cx);
        };
        self.choose_artifact(repo, part.clone(), w, cx);
        match part {
            Part::Item(Group::Stashes, _) => {
                self.artifact_command("git.repositories.stashView", w, cx);
            }
            Part::Item(..) => {}
            _ => self.turn_artifact(repo, line.part.clone(), cx),
        }
    }

    pub(super) fn turn_line(&mut self, id: Id, line: &Line, cx: &mut Context<Self>) {
        if let Id::Git(repo) = id {
            self.turn_artifact(repo, line.part.clone(), cx);
        }
    }

    /// Something has happened that can have moved a branch.
    pub(in crate::workbench) fn look_at_artifacts(&mut self) {
        self.repositories.artifacts.look = true;
    }

    /// Called for each frame, to read what is open.
    pub(in crate::workbench) fn sync_artifacts(&mut self, cx: &mut Context<Self>) {
        let visible = self.inner_open(view_locations::Inner::Repositories) && self.git_may_run();
        if !self.shows_artifacts() {
            self.repositories.artifacts.shelves.clear();
            return;
        }
        if !visible || self.repositories.artifacts.task.is_some() {
            return;
        }
        let look = std::mem::take(&mut self.repositories.artifacts.look);
        let (repos, mut wanted) = (&self.repositories, vec![]);
        for known in &repos.all {
            let root = &known.place.root;
            let is_open = |group: &Group| {
                repos.is_open(root, None) && repos.is_open(root, Some(&Part::Group(*group)))
            };
            let open: Vec<_> = Group::ALL.into_iter().filter(is_open).collect();
            let shelf = repos.artifacts.shelves.get(&known.id);
            let known_groups = shelf.map(|shelf| shelf.groups.keys().copied().collect());
            let known_groups: Vec<_> = known_groups.unwrap_or_default();
            if open
                .iter()
                .any(|group| look || !known_groups.contains(group))
            {
                let stamp = shelf.map(|shelf| shelf.stamp.clone()).unwrap_or_default();
                wanted.push((known.id, root.clone(), stamp, known_groups, open));
            }
        }
        if wanted.is_empty() {
            return;
        }
        let load = cx.background_spawn(async move {
            let read = |(id, root, stamp, known, open): (
                usize,
                PathBuf,
                Stamp,
                Vec<Group>,
                Vec<Group>,
            )| { (id, read(&root, &stamp, known, &open)) };
            wanted.into_iter().map(read).collect::<Vec<_>>()
        });
        self.repositories.artifacts.task = Some(cx.spawn(async move |this, cx| {
            let all = load.await;
            let _ = this.update(cx, |app, cx| {
                let artifacts = &mut app.repositories.artifacts;
                artifacts.task = None;
                let all_known = &app.repositories.all;
                let is_there = |id: &usize| all_known.iter().any(|known| known.id == *id);
                artifacts.shelves.retain(|id, _| is_there(id));
                for (id, read) in all {
                    let shelf = artifacts.shelves.entry(id).or_default();
                    if read.moved {
                        shelf.groups.clear();
                        shelf.stamp = read.stamp;
                    }
                    shelf.groups.extend(read.groups);
                }
                cx.notify();
            });
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use repository::fixture::{put, run};

    fn names(lines: &[Line]) -> Vec<String> {
        let name = |line: &Line| format!("{}{}", "  ".repeat(line.depth), line.name);
        lines.iter().map(name).collect()
    }

    fn item(name: &str) -> Item {
        Item {
            id: format!("refs/heads/{name}"),
            name: name.into(),
            what: What::Tree(Worktree::default()),
        }
    }

    #[test]
    fn slashes_make_folders() {
        let mut all = [
            "new",
            "b/two",
            "old",
            "a/x/one",
            "a/x/two",
            "b/c/three",
            "b/one",
        ]
        .map(item);
        all.sort_by(|a, b| by_folder(&a.name, &b.name));
        let order = all.each_ref().map(|item| item.name.as_str());
        assert_eq!(
            order,
            [
                "a/x/one",
                "a/x/two",
                "b/c/three",
                "b/two",
                "b/one",
                "new",
                "old"
            ]
        );
        let items: Vec<_> = all.iter().enumerate().collect();
        let rows = |group, is_open: &dyn Fn(&Part) -> bool| {
            let mut lines = vec![];
            fill(&mut lines, group, &items, "", 0, &is_open);
            names(&lines)
        };
        assert_eq!(
            rows(Group::Branches, &|_| false),
            ["a/x", "b", "new", "old"]
        );
        assert_eq!(
            rows(Group::Branches, &|_| true),
            [
                "a/x",
                "  one",
                "  two",
                "b",
                "  c",
                "    three",
                "  two",
                "  one",
                "new",
                "old"
            ]
        );
        // The folder of a worktree or the message of a stash is only a name.
        assert_eq!(rows(Group::Stashes, &|_| true), order);
    }

    #[test]
    fn a_time_shows_once_in_a_row() {
        let new = |name: &str, time| {
            let mut found = item(name);
            found.what = What::Stash(Stash {
                commit: String::new(),
                parents: vec![],
                branch: String::new(),
                text: name.into(),
                time,
            });
            found
        };
        let (day, now) = (24 * 60 * 60, 1_000_000);
        let (first, second) = (new("a", now - day), new("b", now - day - 60));
        let older = new("c", now - 2 * day);
        assert_eq!(first.age(None, now), Some(("1 day".into(), false)));
        assert_eq!(second.age(Some(&first), now), Some(("1 day".into(), true)));
        assert_eq!(
            older.age(Some(&second), now),
            Some(("2 days".into(), false))
        );
        assert_eq!(item("d").age(Some(&older), now), None);
    }

    #[test]
    fn groups_are_read_when_something_has_moved() {
        let dir = tempfile::tempdir().unwrap();
        let root = crate::workspace::canonicalize(dir.path()).unwrap();
        let git = |args: &[&str]| run(&root, args);
        git(&["init", "--template=", "-b", "main"]);
        put(&root, "file", "one");
        git(&["add", "file"]);
        git(&["commit", "-m", "first"]);
        git(&["branch", "work/two"]);
        git(&["tag", "v1"]);
        let open = [
            Group::Branches,
            Group::Tags,
            Group::Stashes,
            Group::Worktrees,
        ];
        let all = read(&root, &vec![], vec![], &open);
        let names = |read: &Read| -> Vec<Vec<String>> {
            let items = read.groups.iter().map(|(_, items)| items);
            items
                .map(|items| items.iter().map(|item| item.name.clone()).collect())
                .collect()
        };
        assert!(all.moved);
        let [branches, tags, stashes, trees] = &names(&all)[..] else {
            panic!();
        };
        assert_eq!((branches.len(), &branches[0][..]), (2, "work/two"));
        assert_eq!(
            (&tags[..], stashes.len(), trees.len()),
            (&["v1".to_owned()][..], 0, 1)
        );
        let known: Vec<_> = open[..3].into();
        let again = read(&root, &all.stamp, known.clone(), &open);
        assert!(!again.moved);
        assert_eq!(names(&again), std::slice::from_ref(trees));
        put(&root, "file", "two");
        git(&["stash"]);
        let last = read(&root, &all.stamp, known, &open[2..3]);
        assert!(last.moved && last.groups[0].1[0].name.starts_with("WIP ("));
    }
}
