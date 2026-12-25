//! Which repositories belong to a window: those of its folders, below them,
//! around them, beside open files, and what these have as submodules and
//! worktrees.
use super::*;
use std::{
    collections::{BTreeMap, HashSet},
    sync::Mutex,
};

/// So many programs may run at a time.
const WORKERS: usize = 5;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::workbench) enum Kind {
    #[default]
    Repository,
    Submodule,
    Worktree,
}

/// A checkout with a `.git`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(in crate::workbench) struct Place {
    pub root: PathBuf,
    pub kind: Kind,
    /// The repository that has this one as a submodule or a worktree.
    pub parent: Option<PathBuf>,
}

/// What to do with a repository that is around a folder, not in it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::workbench) enum Around {
    Always,
    Never,
    #[default]
    Prompt,
}

/// What the settings say for one folder.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(in crate::workbench) struct Rules {
    pub enabled: bool,
    pub around: Around,
    /// How deep to look for repositories, or nothing for no limit.
    pub depth: Option<usize>,
    /// Names of folders to leave out.
    pub skipped: Vec<String>,
    /// More folders to look at, from this one.
    pub more: Vec<String>,
    /// How many to open by themselves, or nothing for none.
    pub submodules: Option<usize>,
    pub worktrees: Option<usize>,
}

#[derive(Clone, Debug, Default)]
pub(in crate::workbench) struct Request {
    /// The folders of the window.
    pub folders: Vec<(PathBuf, Rules)>,
    /// Folders of open files.
    pub beside: Vec<(PathBuf, Rules)>,
    /// Whether to look into the folders of the window.
    pub below: bool,
    /// These are open. They stay so while they exist.
    pub open: Vec<Place>,
    /// Somebody wants these, no matter where they are.
    pub wanted: Vec<PathBuf>,
    pub closed: BTreeSet<PathBuf>,
    pub ignored: Vec<PathBuf>,
}

/// More submodules or worktrees than the settings allow.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(in crate::workbench) struct Excess {
    pub root: PathBuf,
    pub what: &'static str,
    pub count: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(in crate::workbench) struct Found {
    pub open: Vec<Place>,
    /// Around the folders. The settings ask before one of them opens.
    pub around: BTreeSet<PathBuf>,
    /// They belong to somebody else, with the name that Git has for them.
    pub foreign: BTreeMap<PathBuf, String>,
    pub excess: Vec<Excess>,
    /// Closed ones that are still there.
    pub closed: BTreeSet<PathBuf>,
}

struct Candidate {
    root: PathBuf,
    rules: Rules,
    /// Nobody asked for it, it was only found below a folder.
    scanned: bool,
    wanted: bool,
    /// An open repository has it as a submodule or a worktree.
    related: bool,
}

enum Answer {
    Place(Place),
    /// The name to call it safe with.
    Foreign(String),
    Nothing,
}

/// The checkout that a folder or a file is in.
pub(in crate::workbench) fn top_of(path: &Path) -> Option<PathBuf> {
    Repository::worktree(path).map(Path::to_owned)
}

/// Whether two names of folders are the same for the system.
fn same_name(one: &str, two: &str) -> bool {
    if cfg!(any(windows, target_os = "macos")) {
        one.to_lowercase() == two.to_lowercase()
    } else {
        one == two
    }
}

/// Folders below another one that have a `.git`, the nearest first.
fn below(folder: &Path, rules: &Rules) -> Vec<PathBuf> {
    let mut found = vec![];
    let (mut level, mut depth) = (vec![folder.to_owned()], 0);
    while !level.is_empty() {
        let deeper = rules.depth.is_none_or(|most| depth < most);
        let mut next = vec![];
        let all = level.iter().zip(files::read_dirs(&level));
        for (at, entries) in all.filter_map(|(at, entries)| Some((at, entries.ok()?))) {
            let mut children = vec![];
            for entry in entries {
                let name = entry.name();
                if name == ".git" {
                    if depth > 0 {
                        found.push(at.clone());
                    }
                } else if deeper
                    && entry.is_dir()
                    && !(rules.skipped.iter()).any(|skipped| same_name(skipped, &name))
                {
                    children.push(entry.path());
                }
            }
            children.sort();
            next.extend(children);
        }
        (level, depth) = (next, depth + 1);
    }
    found
}

/// Folders that the setting names. Only those below the folder count.
fn named(folder: &Path, names: &[String]) -> Vec<PathBuf> {
    let names = names.iter().map(String::as_str);
    let names = names.filter(|name| *name != ".git" && !is_whole(folder, name));
    let paths = names.map(|name| ground::typed(folder, name));
    paths.filter_map(|path| top_of(&path)).collect()
}

fn is_whole(folder: &Path, name: &str) -> bool {
    match remote::authority(folder) {
        Some(authority) => name.starts_with('/') || remote::git::path(authority, name).is_some(),
        None => Path::new(name).is_absolute(),
    }
}

/// A path that Git has written.
fn native(path: &Path) -> PathBuf {
    files::canonicalize(path).unwrap_or_else(|_| path.components().collect())
}

/// A path that Git tells, whole or seen from this folder.
fn told_from(root: &Path, text: &str) -> PathBuf {
    match remote::is(root) {
        true => ground::named(root, text),
        false => root.join(text),
    }
}

/// The repository whose worktree this is, as its `.git` says.
fn main_of(root: &Path) -> Option<PathBuf> {
    let text = files::read_to_string(root.join(".git")).ok()?;
    let place = told_from(root, text.strip_prefix("gitdir:")?.trim());
    let around = place.parent().filter(|path| path.ends_with("worktrees"))?;
    let git = around.parent().filter(|path| path.ends_with(".git"))?;
    files::canonicalize(git.parent()?).ok()
}

/// The name of somebody else's repository in the message of Git.
fn foreign(message: &str) -> Option<String> {
    message
        .contains("detected dubious ownership")
        .then_some(())?;
    let command = "git config --global --add safe.directory ";
    let line = message.lines().find_map(|line| line.split_once(command))?;
    let name = line.1.trim();
    // Quoted for a shell, where a quote inside becomes '\''.
    let quoted = name
        .strip_prefix('\'')
        .and_then(|rest| rest.strip_suffix('\''));
    Some(quoted.map_or_else(
        || name.to_owned(),
        |text| text.replace(r"'\''", "'").replace(r"'\!'", "!"),
    ))
}

fn ask(root: &Path) -> Answer {
    ahead::reading("place", root, || ask_git(root))
}

fn ask_git(root: &Path) -> Answer {
    let git = root.join(".git");
    if files::symlink_metadata(git).map_or(true, |meta| meta.is_symlink()) {
        return Answer::Nothing;
    }
    let mut git = git_process(root);
    let output = git
        .args(["rev-parse", "--show-toplevel", "--git-dir"])
        .args(["--git-common-dir", "--show-superproject-working-tree"])
        .output();
    let Ok(output) = output else {
        return Answer::Nothing;
    };
    if !output.status.success() {
        let message = String::from_utf8_lossy(&output.stderr);
        return foreign(&message).map_or(Answer::Nothing, Answer::Foreign);
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let mut lines = text.lines();
    let mut line = || {
        let line = lines.next().filter(|line| !line.is_empty())?;
        Some(native(&told_from(root, line)))
    };
    let (Some(top), Some(own), Some(common)) = (line(), line(), line()) else {
        return Answer::Nothing;
    };
    if top != root {
        return Answer::Nothing;
    }
    let above = line();
    let (kind, parent) = if own != common {
        (Kind::Worktree, common.parent().map(Path::to_owned))
    } else if above.is_some() {
        (Kind::Submodule, above)
    } else {
        (Kind::Repository, None)
    };
    Answer::Place(Place {
        root: root.to_owned(),
        kind,
        parent,
    })
}

/// Do the same for all of them, several at a time. The order stays.
fn each<T: Sync, R: Send>(all: &[T], run: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let next = Mutex::new(0..all.len());
    let done = Mutex::new(vec![]);
    std::thread::scope(|scope| {
        for _ in 0..WORKERS.min(all.len()) {
            scope.spawn(|| {
                loop {
                    let ix = next.lock().unwrap().next();
                    let Some(ix) = ix else { return };
                    let result = run(&all[ix]);
                    done.lock().unwrap().push((ix, result));
                }
            });
        }
    });
    let mut done = done.into_inner().unwrap();
    done.sort_by_key(|(ix, _)| *ix);
    done.into_iter().map(|(_, result)| result).collect()
}

/// The paths in `.gitmodules`.
fn submodules(root: &Path) -> Vec<PathBuf> {
    let file = root.join(".gitmodules");
    if !files::is_file(file) {
        return vec![];
    }
    let args = ["config", "--null", "--file", ".gitmodules", "--get-regexp"];
    let raw = output(git(root).args(args).arg(r"^submodule\..*\.path$"), 1 << 20);
    let raw = raw.unwrap_or_default();
    let entries = raw.split(|&byte| byte == 0);
    let paths = entries.filter_map(|entry| {
        let end = entry.iter().position(|&byte| byte == b'\n')?;
        told(&entry[end + 1..]).ok()
    });
    paths.map(|path| root.join(path)).collect()
}

fn worktrees(root: &Path) -> Vec<PathBuf> {
    if !files::is_dir(root.join(".git").join("worktrees")) {
        return vec![];
    }
    let raw = output(git(root).args(["worktree", "list", "--porcelain"]), 1 << 20);
    let text = String::from_utf8_lossy(&raw.unwrap_or_default()).into_owned();
    let paths = text
        .lines()
        .filter_map(|line| line.strip_prefix("worktree "))
        .map(|line| native(&ground::named(root, line)));
    paths.filter(|path| path != root).collect()
}

/// The submodules and worktrees that open with a repository.
fn related(place: &Place, rules: &Rules, excess: &mut Vec<Excess>) -> Vec<PathBuf> {
    let mut all = vec![];
    let mut add = |what, paths: Vec<PathBuf>, most: usize| {
        if paths.len() > most {
            excess.push(Excess {
                root: place.root.clone(),
                what,
                count: paths.len(),
            });
        }
        all.extend(paths.into_iter().take(most));
    };
    if let Some(most) = rules.submodules {
        add("submodules", submodules(&place.root), most);
    }
    if let Some(most) = rules.worktrees
        && place.kind != Kind::Worktree
    {
        add("worktrees", worktrees(&place.root), most);
    }
    all.retain(|path| files::exists(path.join(".git")));
    all
}

impl Request {
    fn rules(&self, path: &Path) -> Rules {
        let folders = self.folders.iter();
        let around = folders.filter(|(folder, _)| path.starts_with(folder));
        let inner = around.max_by_key(|(folder, _)| folder.as_os_str().len());
        let beside = || self.beside.iter().find(|(at, _)| at.starts_with(path));
        let first = || self.folders.first().or(self.beside.first());
        let found = inner.or_else(beside).or_else(first);
        found.map(|(_, rules)| rules.clone()).unwrap_or_default()
    }

    /// What to look at first.
    fn candidates(&self) -> Vec<Candidate> {
        let mut all = vec![];
        let mut add = |root, rules: &Rules, scanned, wanted| {
            all.push(Candidate {
                root,
                rules: rules.clone(),
                scanned,
                wanted,
                related: false,
            });
        };
        for place in &self.open {
            add(place.root.clone(), &self.rules(&place.root), false, true);
        }
        for root in &self.wanted {
            add(root.clone(), &self.rules(root), false, true);
        }
        let folders = self.folders.iter().filter(|(_, rules)| rules.enabled);
        for (folder, rules) in folders.clone() {
            if let Some(root) = top_of(folder) {
                add(root, rules, false, false);
            }
        }
        for (folder, rules) in folders.filter(|_| self.below) {
            let more = named(folder, &rules.more);
            for root in below(folder, rules).into_iter().chain(more) {
                add(root, rules, true, false);
            }
        }
        for (folder, rules) in self.beside.iter().filter(|(_, rules)| rules.enabled) {
            if let Some(root) = top_of(folder) {
                add(root, rules, false, false);
            }
        }
        all
    }

    /// A window without folders opens every repository.
    fn is_outside(&self, root: &Path) -> bool {
        let mut folders = self.folders.iter();
        !self.folders.is_empty() && !folders.any(|(folder, _)| root.starts_with(folder))
    }
}

/// Find all repositories of a window. This takes a while.
pub(in crate::workbench) fn look(request: &Request) -> Found {
    let mut found = Found::default();
    let mut seen = HashSet::new();
    let first = request.folders.first().or(request.beside.first());
    let mut next = match first {
        Some((folder, _)) => ahead::reading("candidates", folder, || request.candidates()),
        None => request.candidates(),
    };
    while !next.is_empty() {
        let mut round: Vec<Candidate> = vec![];
        for candidate in next.drain(..) {
            let root = &candidate.root;
            if !seen.insert(root.clone())
                || !candidate.rules.enabled
                || request.ignored.contains(root)
            {
                continue;
            }
            if !candidate.wanted {
                if request.closed.contains(root) {
                    continue;
                }
                let is_known = || {
                    let open = found.open.iter().map(|place| &place.root);
                    let mut open = open.chain(round.iter().map(|other| &other.root));
                    main_of(root).is_some_and(|main| open.any(|root| *root == main))
                };
                let opens = candidate.related || candidate.rules.around == Around::Always;
                if !opens && request.is_outside(root) && !is_known() {
                    found.around.insert(root.clone());
                    continue;
                }
            }
            round.push(candidate);
        }
        let answers = each(&round, |candidate| {
            let mut open = request.open.iter();
            let known = open.find(|place| {
                place.root == candidate.root && files::exists(place.root.join(".git"))
            });
            known.map_or_else(
                || ask(&candidate.root),
                |place| Answer::Place(place.clone()),
            )
        });
        let mut places = vec![];
        for (candidate, answer) in round.into_iter().zip(answers) {
            match answer {
                Answer::Place(place) => {
                    let is_submodule = place.kind == Kind::Submodule;
                    if candidate.scanned && is_submodule && candidate.rules.submodules.is_none() {
                        // Only the repository around it may open it.
                        continue;
                    }
                    places.push((place, candidate.rules));
                }
                Answer::Foreign(name) => {
                    found.foreign.insert(candidate.root, name);
                }
                Answer::Nothing => {}
            }
        }
        let more = each(&places, |(place, rules)| {
            let mut excess = vec![];
            let paths = ahead::reading("related", &place.root, || {
                related(place, rules, &mut excess)
            });
            (paths, excess)
        });
        for ((place, rules), (paths, excess)) in places.into_iter().zip(more) {
            found.open.push(place);
            found.excess.extend(excess);
            next.extend(paths.into_iter().map(|root| Candidate {
                root,
                rules: rules.clone(),
                scanned: false,
                wanted: false,
                related: true,
            }));
        }
    }
    let closed = request.closed.iter();
    found.closed = closed
        .filter(|root| files::exists(root.join(".git")))
        .cloned()
        .collect();
    found
}

/// Read the state of all of them, and hand out each one when it is there.
pub(in crate::workbench) fn read_all(
    roots: &[(PathBuf, Reading)],
    sender: &async_channel::Sender<(PathBuf, Repository)>,
) {
    each(roots, |(root, reading)| {
        if !sender.is_closed() {
            let _ = sender.send_blocking((root.clone(), Repository::load_as(root, *reading)));
        }
    });
}

/// Tell Git that a folder is fine although it belongs to somebody else.
/// This changes the configuration of the user, so only do it when asked to.
pub(in crate::workbench) fn call_safe(root: &Path, name: &str) -> tool::Done {
    let args = ["config", "--global", "--add", "safe.directory", name];
    tool::Tool::outside(root).run(&args).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;
    use fixture::{run, seed, write};
    use std::fs;

    fn folder(base: &Path, name: &str) -> PathBuf {
        let path = base.join(name);
        fs::create_dir_all(&path).unwrap();
        path
    }

    fn repository(base: &Path, name: &str) -> PathBuf {
        let path = folder(base, name);
        run(&path, &["init", "--template=", "-b", "main"]);
        path
    }

    /// The settings as they are at first.
    fn rules() -> Rules {
        Rules {
            enabled: true,
            depth: Some(1),
            skipped: vec!["node_modules".into()],
            submodules: Some(10),
            ..Default::default()
        }
    }

    fn window(folder: &Path, rules: Rules) -> Request {
        Request {
            folders: vec![(folder.to_owned(), rules)],
            below: true,
            ..Default::default()
        }
    }

    fn roots(found: &Found) -> Vec<&Path> {
        found
            .open
            .iter()
            .map(|place| place.root.as_path())
            .collect()
    }

    #[test]
    fn folders_below_are_found_as_deep_as_the_setting_says() {
        let dir = tempfile::tempdir().unwrap();
        let base = crate::workspace::canonicalize(dir.path()).unwrap();
        let work = folder(&base, "work");
        let names = ["api", "deep/web", "deep/er/still", "node_modules/x"];
        let [api, web, still, skipped] = names.map(|name| repository(&work, name));
        let look_at = |rules, below| {
            let request = Request {
                below,
                ..window(&work, rules)
            };
            look(&request)
        };
        assert_eq!(roots(&look_at(rules(), true)), [&api]);
        assert!(look_at(rules(), false).open.is_empty());
        let deep = |depth| Rules { depth, ..rules() };
        assert!(look_at(deep(Some(0)), true).open.is_empty());
        assert_eq!(roots(&look_at(deep(Some(2)), true)), [&api, &web]);
        assert_eq!(roots(&look_at(deep(None), true)), [&api, &web, &still]);
        let all = Rules {
            skipped: vec![],
            ..deep(Some(2))
        };
        assert_eq!(roots(&look_at(all, true)), [&api, &web, &skipped]);
        let more = Rules {
            more: vec!["deep/web".into(), ".git".into(), base.display().to_string()],
            ..rules()
        };
        assert_eq!(roots(&look_at(more, true)), [&api, &web]);
        let off = Rules {
            enabled: false,
            ..rules()
        };
        assert_eq!(look_at(off, true), Found::default());
        // What is no repository although it has the folder.
        folder(&work, "broken/.git");
        assert_eq!(roots(&look_at(rules(), true)), [&api]);
    }

    #[test]
    fn a_repository_around_the_folder_waits_for_an_answer() {
        let dir = tempfile::tempdir().unwrap();
        let base = crate::workspace::canonicalize(dir.path()).unwrap();
        let top = repository(&base, "top");
        let work = folder(&top, "sub");
        let mut request = window(&work, rules());
        let found = look(&request);
        assert!(found.open.is_empty());
        assert_eq!(found.around, BTreeSet::from([top.clone()]));
        // Nobody asks about one that somebody has closed.
        request.closed = BTreeSet::from([top.clone()]);
        assert!(look(&request).around.is_empty());
        request.closed.clear();
        request.wanted = vec![top.clone()];
        assert_eq!(roots(&look(&request)), [&top]);
        request.wanted.clear();
        request.folders[0].1.around = Around::Always;
        assert_eq!(roots(&look(&request)), [&top]);
        // Without a folder in the window every file may bring its repository.
        let beside = Request {
            beside: vec![(work, rules())],
            ..Default::default()
        };
        assert_eq!(roots(&look(&beside)), [&top]);
    }

    #[test]
    fn closed_and_ignored_repositories_stay_away() {
        let dir = tempfile::tempdir().unwrap();
        let base = crate::workspace::canonicalize(dir.path()).unwrap();
        let [one, two, three] = ["one", "two", "three"].map(|name| repository(&base, name));
        let mut request = window(&base, rules());
        request.closed = BTreeSet::from([one.clone(), base.join("gone")]);
        request.ignored = vec![two.clone()];
        let found = look(&request);
        assert_eq!(roots(&found), [&three]);
        assert_eq!(found.closed, BTreeSet::from([one.clone()]));
        // What is open keeps its place, and comes before what is new.
        request.open = found.open;
        request.closed.clear();
        assert_eq!(roots(&look(&request)), [&three, &one]);
        fs::remove_dir_all(three.join(".git")).unwrap();
        assert_eq!(roots(&look(&request)), [&one]);
    }

    #[test]
    fn submodules_and_worktrees_belong_to_a_repository() {
        let dir = tempfile::tempdir().unwrap();
        let base = crate::workspace::canonicalize(dir.path()).unwrap();
        let (root, _, origin) = seed(&base);
        let origin = origin.to_str().unwrap();
        for name in ["libs/one", "two"] {
            let args = ["-c", "protocol.file.allow=always", "submodule", "add"];
            run(&root, &[&args[..], &[origin, name]].concat());
        }
        write(&root, "with modules");
        let tree = base.join("tree");
        run(
            &root,
            &["worktree", "add", "-b", "side", tree.to_str().unwrap()],
        );
        let [one, two] = ["libs/one", "two"].map(|name| root.join(name));

        let found = look(&window(&root, rules()));
        // One is below another folder, but the repository names it.
        assert_eq!(roots(&found), [&root, &two, &one]);
        let place = |ix: usize| (found.open[ix].kind, found.open[ix].parent.as_ref());
        assert_eq!(place(0), (Kind::Repository, None));
        assert_eq!(place(1), (Kind::Submodule, Some(&root)));
        assert_eq!(place(2), (Kind::Submodule, Some(&root)));
        let without = Rules {
            submodules: None,
            ..rules()
        };
        assert_eq!(roots(&look(&window(&root, without.clone()))), [&root]);

        let limited = Rules {
            submodules: Some(1),
            worktrees: Some(0),
            depth: Some(0),
            ..rules()
        };
        let found = look(&window(&root, limited));
        assert_eq!(roots(&found), [&root, &one]);
        let excess = |what, count| Excess {
            root: root.clone(),
            what,
            count,
        };
        assert_eq!(
            found.excess,
            [excess("submodules", 2), excess("worktrees", 1)]
        );

        let with_trees = Rules {
            worktrees: Some(50),
            ..without.clone()
        };
        let found = look(&window(&root, with_trees));
        assert_eq!(roots(&found), [&root, &tree]);
        assert_eq!(found.open[1].kind, Kind::Worktree);
        assert_eq!(found.open[1].parent.as_ref(), Some(&root));
        // A file in a worktree of an open repository needs no question.
        let mut request = window(&root, without.clone());
        request.beside = vec![(tree.clone(), without)];
        let found = look(&request);
        assert_eq!(
            (roots(&found), found.around.len()),
            (vec![&*root, &*tree], 0)
        );
    }

    #[test]
    fn the_message_of_git_names_a_foreign_repository() {
        let text = |name: &str| {
            format!(
                "fatal: detected dubious ownership in repository at 'C:/a b'\n\
                'C:/a b' is owned by:\n\tsomebody\n\
                To add an exception for this directory, call:\n\n\
                \tgit config --global --add safe.directory {name}\n"
            )
        };
        assert_eq!(foreign(&text("C:/a")).as_deref(), Some("C:/a"));
        assert_eq!(foreign(&text("'C:/a b'")).as_deref(), Some("C:/a b"));
        let share = "%(prefix)///server/share";
        assert_eq!(foreign(&text(share)).as_deref(), Some(share));
        assert_eq!(foreign("fatal: not a git repository"), None);
    }

    #[test]
    fn a_foreign_repository_opens_when_it_is_called_safe() {
        let dir = tempfile::tempdir().unwrap();
        let base = crate::workspace::canonicalize(dir.path()).unwrap();
        let root = repository(&base, "their's own");
        fs::write(base.join(FOREIGN), "").unwrap();
        let request = window(&root, rules());
        let found = look(&request);
        assert!(found.open.is_empty());
        let name = found.foreign[&root].clone();
        call_safe(&root, &name).unwrap();
        let found = look(&request);
        assert_eq!((roots(&found), found.foreign.len()), (vec![&*root], 0));
    }

    #[test]
    fn all_are_read_and_the_order_stays() {
        let numbers: Vec<_> = (0..100).collect();
        let doubled = each(&numbers, |number| number * 2);
        assert_eq!(doubled, numbers.iter().map(|n| n * 2).collect::<Vec<_>>());
        assert!(each(&[] as &[u8], |_| ()).is_empty());
        let dir = tempfile::tempdir().unwrap();
        let base = crate::workspace::canonicalize(dir.path()).unwrap();
        let all = ["a", "b"].map(|name| repository(&base, name));
        let (sender, states) = async_channel::unbounded();
        let ask = all.clone().map(|root| (root, Reading::default()));
        read_all(&ask, &sender);
        drop(sender);
        let mut read = BTreeMap::new();
        while let Ok((root, git)) = states.recv_blocking() {
            read.insert(root, git.branch);
        }
        assert_eq!(read, all.map(|root| (root, "main".to_owned())).into());
    }
}
