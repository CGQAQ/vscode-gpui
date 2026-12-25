//! What Git says about files, for every list that shows them: a letter and a
//! color for changes, a dot for the folders around them, and only a color for
//! what Git ignores.
use super::{changes, repositories::Known, repository};
use crate::{theme, workbench::Workbench};
use gpui::{App, AppContext, Context, Task};
use repository::{Change, Repository, discovery::Kind};
use std::{
    collections::{BTreeMap, HashMap},
    path::{Path, PathBuf},
    time::Duration,
};

/// What is special about a file or a folder.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::workbench) enum Look {
    /// The state, and whether it is staged.
    Changed(&'static str, bool),
    Submodule,
}

impl Look {
    fn of(change: &Change) -> Self {
        let status = match change.status.as_str() {
            _ if change.conflict => "!",
            "A" => "A",
            "C" => "C",
            "D" => "D",
            "R" => "R",
            "T" => "T",
            "U" => "U",
            _ => "M",
        };
        Self::Changed(status, change.staged)
    }

    fn letter(self) -> &'static str {
        match self {
            Self::Changed(letter, _) => letter,
            Self::Submodule => "S",
        }
    }

    pub fn color(self, surface: u32, cx: &App) -> Option<u32> {
        let (status, staged) = match self {
            Self::Changed(status, staged) => (status, staged),
            Self::Submodule => {
                let usual = theme::palette(cx).link;
                let name = "gitDecoration.submoduleResourceForeground";
                return Some(theme::color(cx, name, surface, usual));
            }
        };
        let usual = theme::git(cx, status, surface)?;
        let staged = match status {
            _ if !staged => return Some(usual),
            "M" | "T" => "gitDecoration.stageModifiedResourceForeground",
            "D" => "gitDecoration.stageDeletedResourceForeground",
            _ => return Some(usual),
        };
        Some(theme::color(cx, staged, surface, usual))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::workbench) struct Mark {
    pub look: Look,
    /// The words for the file itself. A folder around changes has none.
    word: Option<&'static str>,
    /// There are changes in the folder.
    pub inside: bool,
}

impl Mark {
    pub fn letter(&self) -> Option<&'static str> {
        self.word.map(|_| self.look.letter())
    }

    pub fn word(&self) -> Option<&'static str> {
        self.word
    }
}

/// A repository when the marks were made.
#[derive(PartialEq)]
struct Seen {
    root: PathBuf,
    submodule: bool,
    /// Without changes if a setting hides them.
    changes: Vec<Change>,
}

#[derive(Default)]
pub(in crate::workbench) struct Marks {
    seen: Vec<Seen>,
    pub of: HashMap<PathBuf, Mark>,
}

fn marks(seen: &[Seen]) -> HashMap<PathBuf, Mark> {
    let mut own: BTreeMap<&Path, Mark> = BTreeMap::new();
    let mark = |look, word| Mark {
        look,
        word: Some(word),
        inside: false,
    };
    for repo in seen.iter().filter(|repo| repo.submodule) {
        own.insert(&repo.root, mark(Look::Submodule, "Submodule"));
    }
    // A file can be in several groups, and the last of them counts.
    let rank = |change: &Change| match change.conflict {
        true => 3,
        false if change.staged => 0,
        false if change.status == "U" => 1,
        false => 2,
    };
    let mut all: Vec<_> = seen.iter().flat_map(|repo| &repo.changes).collect();
    all.sort_by_key(|change| rank(change));
    let submodules: Vec<_> = own.keys().copied().collect();
    for change in all {
        // It keeps its own letter, whatever is new in it.
        if submodules.contains(&change.path.as_path()) {
            continue;
        }
        own.insert(&change.path, mark(Look::of(change), changes::word(change)));
    }
    let mut marks: HashMap<PathBuf, Mark> = own
        .iter()
        .map(|(path, mark)| (path.to_path_buf(), *mark))
        .collect();
    // The first change in a folder gives it the color. What was deleted is not
    // in the folder any more.
    for (path, mark) in own {
        if matches!(mark.look, Look::Submodule | Look::Changed("D", _)) {
            continue;
        }
        for folder in path.ancestors().skip(1) {
            let around = marks.entry(folder.to_owned()).or_insert(Mark {
                look: mark.look,
                word: None,
                inside: false,
            });
            // The folders above have their dot already.
            if std::mem::replace(&mut around.inside, true) {
                break;
            }
        }
    }
    marks
}

/// How long to wait for more names before Git is asked about them.
const PAUSE: Duration = Duration::from_millis(300);
const MOST: usize = 20_000;

/// The names that Git ignores, as far as a list showed them.
#[derive(Default)]
pub(in crate::workbench) struct Ignored {
    known: HashMap<PathBuf, (bool, u64)>,
    /// Counts what can change the answers.
    age: u64,
    due: bool,
    asking: Option<Task<()>>,
}

impl Ignored {
    pub fn has(&self, path: &Path) -> bool {
        self.known.get(path).is_some_and(|(ignored, _)| *ignored)
    }

    /// Ask again. Until then the old answers count.
    pub fn forget(&mut self) {
        self.age += 1;
        self.due = true;
    }

    fn unknown(&self, path: &Path) -> bool {
        self.known.get(path).is_none_or(|(_, age)| *age != self.age)
    }
}

impl Workbench {
    /// Whether the files of a repository have marks.
    fn marks_in(&self, root: &Path) -> bool {
        self.git_setting_in(root, "decorations.enabled") != false
    }

    /// Follow the changes of all repositories.
    pub(in crate::workbench) fn sync_git_marks(&mut self) {
        let all = self.repositories.all.iter();
        let of = |known: &Known| {
            (
                known.place.kind == Kind::Submodule,
                known.place.root.clone(),
            )
        };
        let mut now: Vec<(bool, PathBuf, &Repository)> = all
            .map(|known| {
                let (submodule, root) = of(known);
                (submodule, root, self.state_of(known))
            })
            .collect();
        if now.is_empty() {
            now.push((false, self.git_root().to_owned(), &self.git));
        }
        let shown = |root: &Path, git: &'_ Repository| match self.marks_in(root) {
            true => git.changes.len(),
            false => 0,
        };
        let seen = &self.git_marks.seen;
        let same = seen.len() == now.len()
            && seen.iter().zip(&now).all(|(seen, (submodule, root, git))| {
                let count = shown(root, git);
                seen.root == *root
                    && seen.submodule == (*submodule && self.marks_in(root))
                    && seen.changes == git.changes[..count]
            });
        if same {
            return;
        }
        let seen: Vec<_> = now
            .into_iter()
            .map(|(submodule, root, git)| Seen {
                submodule: submodule && self.marks_in(&root),
                changes: git.changes[..shown(&root, git)].to_vec(),
                root,
            })
            .collect();
        self.git_marks = Marks {
            of: marks(&seen),
            seen,
        };
        self.ignored_names.forget();
    }

    pub(in crate::workbench) fn git_mark(&self, path: &Path) -> Option<Mark> {
        let mark = self.git_marks.of.get(path)?;
        // The name of a single folder is the title of the view.
        let project = &self.workspace.project;
        (project.multi() || !project.is_root(path)).then_some(*mark)
    }

    /// Ask Git which of the names on the screen it ignores.
    pub(in crate::workbench) fn ask_ignored(&mut self, news: bool, cx: &mut Context<Self>) {
        if !(news || self.ignored_names.due) || self.ignored_names.asking.is_some() {
            return;
        }
        self.ignored_names.due = false;
        if !self.git_may_run() || self.repositories.all.is_empty() {
            return;
        }
        let mut wanted: BTreeMap<PathBuf, Vec<PathBuf>> = BTreeMap::new();
        for path in self.file_decorations.watched() {
            if !(path.is_absolute() || crate::remote::is(path)) || !self.ignored_names.unknown(path)
            {
                continue;
            }
            let around = self.repositories.around(path);
            let root = around.map(|known| &known.place.root);
            if let Some(root) = root.filter(|root| *root != path && self.marks_in(root)) {
                wanted.entry(root.clone()).or_default().push(path.clone());
            }
        }
        if wanted.is_empty() {
            return;
        }
        let age = self.ignored_names.age;
        let pause = cx.background_executor().timer(PAUSE);
        self.ignored_names.asking = Some(cx.spawn(async move |this, cx| {
            pause.await;
            let ask = cx.background_spawn(async move {
                let ask = |(root, paths): (PathBuf, Vec<PathBuf>)| {
                    // An older Git, or a folder that is gone, has no answer.
                    let ignored = repository::ignored(&root, &paths).unwrap_or_default();
                    let answer = move |path: PathBuf| (ignored.contains(&path), path);
                    paths.into_iter().map(answer).collect::<Vec<_>>()
                };
                wanted.into_iter().flat_map(ask).collect::<Vec<_>>()
            });
            let answers = ask.await;
            let _ = this.update(cx, |app, cx| {
                let names = &mut app.ignored_names;
                names.asking = None;
                if names.known.len() > MOST {
                    names.known.clear();
                }
                let mut changed = false;
                for (ignored, path) in answers {
                    changed |= names.has(&path) != ignored;
                    names.known.insert(path, (ignored, age));
                }
                // Other names can have come in the meantime.
                names.due = true;
                if changed {
                    cx.notify();
                }
            });
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use repository::fixture::{put, run};

    #[test]
    fn folders_show_that_something_in_them_changed() {
        let dir = tempfile::tempdir().unwrap();
        let root = crate::workspace::canonicalize(dir.path()).unwrap();
        run(&root, &["init", "--template=", "-b", "main"]);
        for file in ["a/old.txt", "b/c/kept.txt", "both.txt", "gone/file.txt"] {
            put(&root, file, "one\n");
        }
        run(&root, &["add", "."]);
        run(
            &root,
            &[
                "-c",
                "user.name=a",
                "-c",
                "user.email=a@b",
                "commit",
                "-m",
                "One",
            ],
        );
        put(&root, "a/old.txt", "two\n");
        put(&root, "a/new.txt", "one\n");
        put(&root, "both.txt", "two\n");
        run(&root, &["add", "both.txt"]);
        put(&root, "both.txt", "three\n");
        std::fs::remove_dir_all(root.join("gone")).unwrap();
        let found = |submodule| {
            marks(&[Seen {
                root: root.clone(),
                submodule,
                changes: Repository::load(&root).changes,
            }])
        };
        let all = found(false);
        let own = |path: &str| {
            let mark = all.get(&root.join(path))?;
            Some((mark.letter(), mark.inside))
        };
        assert_eq!(own("a/old.txt"), Some((Some("M"), false)));
        assert_eq!(own("a/new.txt"), Some((Some("U"), false)));
        // The first one in the folder gives it the color.
        assert_eq!(own("a"), Some((None, true)));
        assert_eq!(all[&root.join("a")].look, Look::Changed("U", false));
        assert_eq!(own("b"), None);
        assert_eq!(own("gone/file.txt"), Some((Some("D"), false)));
        assert_eq!(own("gone"), None);
        // The change that is not staged counts.
        let both = all[&root.join("both.txt")];
        assert_eq!(
            (both.look, both.word()),
            (Look::Changed("M", false), Some("Modified"))
        );
        assert!(all[&root].inside && all[root.parent().unwrap()].inside);
        // A submodule has a letter and a dot, and keeps its own color.
        let all = found(true);
        assert_eq!(all[&root].look, Look::Submodule);
        assert_eq!((all[&root].letter(), all[&root].inside), (Some("S"), true));
    }

    #[test]
    fn answers_get_old_but_stay_until_there_are_new_ones() {
        let mut names = Ignored::default();
        let path = Path::new("target");
        assert!(names.unknown(path) && !names.has(path));
        names.known.insert(path.into(), (true, 0));
        assert!(!names.unknown(path) && names.has(path));
        names.forget();
        assert!(names.unknown(path) && names.has(path) && names.due);
    }
}
