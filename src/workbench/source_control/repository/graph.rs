//! Commits with their parents and names, for the graph in Source Control.
use super::{timeline::oid, *};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::workbench) enum Kind {
    Branch,
    Remote,
    Tag,
    /// HEAD without a branch.
    Commit,
}

/// A name for a commit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::workbench) struct Ref {
    /// Such as `refs/heads/main`.
    pub id: String,
    pub name: String,
    pub kind: Kind,
    pub commit: String,
}

impl Ref {
    fn new(id: &str, commit: &str) -> Option<Self> {
        let (kind, name) = if let Some(name) = id.strip_prefix("refs/heads/") {
            (Kind::Branch, name)
        } else if let Some(name) = id.strip_prefix("refs/remotes/") {
            (Kind::Remote, name)
        } else {
            (Kind::Tag, id.strip_prefix("refs/tags/")?)
        };
        Some(Self {
            id: id.into(),
            name: name.into(),
            kind,
            commit: commit.into(),
        })
    }
}

/// The names in a repository, and those that belong to what is checked out.
#[derive(Clone, Debug, Default, PartialEq)]
pub(in crate::workbench) struct Refs {
    /// The folder of the worktree.
    pub repo: PathBuf,
    pub all: Vec<Ref>,
    pub head: Option<Ref>,
    /// The branch that the current one is pushed to.
    pub remote: Option<Ref>,
    /// The branch that the current one comes from, if that is another one.
    pub base: Option<Ref>,
}

impl Refs {
    pub fn load(root: &Path) -> Result<Self> {
        ahead::reading("refs", root, || {
            if Repository::worktree(root).is_none() {
                return Ok(Self::default());
            }
            let repo = worktree(root)?;
            let format = "--format=%(HEAD)%00%(refname)%00%(objectname)%00%(*objectname)%00%(upstream)%00%(symref)%00";
            let data = output(
                git(repo).args(["for-each-ref", format]).args([
                    "refs/heads",
                    "refs/remotes",
                    "refs/tags",
                ]),
                LIMIT,
            )?;
            let (mut refs, upstream, defaults) = Self::parse(&String::from_utf8_lossy(&data))?;
            refs.repo = repo.to_owned();
            if refs.head.is_none() {
                // Without a branch, HEAD itself is what counts. A new repository
                // has a branch, but no commit yet.
                let head = output(git(repo).args(["rev-parse", "-q", "--verify", "HEAD"]), 256);
                let head = head.ok().and_then(|id| String::from_utf8(id).ok());
                refs.head = head.and_then(|id| oid(id.trim()).ok()).map(|commit| Ref {
                    id: commit.clone(),
                    name: commit[..7].into(),
                    kind: Kind::Commit,
                    commit,
                });
                return Ok(refs);
            }
            let find = |id: &str| refs.all.iter().find(|other| other.id == id).cloned();
            refs.remote = upstream.as_deref().and_then(find);
            let Some(head) = &refs.head else {
                return Ok(refs);
            };
            let key = format!("branch.{}.vscode-merge-base", head.name);
            let chosen = output(git(repo).args(["config", "--get", &key]), 4096).ok();
            let chosen = chosen.map(|name| String::from_utf8_lossy(&name).trim().to_owned());
            let remote = refs.remote.as_ref().map_or("origin", |remote| {
                remote.name.split('/').next().unwrap_or_default()
            });
            let usual = defaults.get(&format!("refs/remotes/{remote}/HEAD"));
            let base = chosen
                .and_then(|name| find(&format!("refs/remotes/{name}")))
                .or_else(|| usual.and_then(|id| find(id)));
            refs.base = base.filter(|base| Some(base) != refs.remote.as_ref());
            Ok(refs)
        })
    }

    /// The names, the upstream of the current branch, and names for others.
    fn parse(text: &str) -> Result<(Self, Option<String>, BTreeMap<String, String>)> {
        let (mut refs, mut upstream) = (Self::default(), None);
        let mut links = BTreeMap::new();
        for line in text.lines() {
            let fields: Vec<_> = line.split('\0').collect();
            let [head, id, object, peeled, follows, link, ""] = fields[..] else {
                bail!("Unexpected Git reference");
            };
            if !link.is_empty() {
                links.insert(id.to_owned(), link.to_owned());
                continue;
            }
            let commit = oid(if peeled.is_empty() { object } else { peeled })?;
            let Some(found) = Ref::new(id, &commit) else {
                continue;
            };
            if head == "*" {
                upstream = (!follows.is_empty()).then(|| follows.to_owned());
                refs.head = Some(found.clone());
            }
            refs.all.push(found);
        }
        Ok((refs, upstream, links))
    }

    pub fn find(&self, id: &str) -> Option<&Ref> {
        let current = self.head.iter().filter(|head| head.id == id);
        current.chain(&self.all).find(|other| other.id == id)
    }

    /// The names that show without a choice.
    pub fn current(&self) -> Vec<Ref> {
        let current = [&self.head, &self.remote, &self.base];
        current.into_iter().flatten().cloned().collect()
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(in crate::workbench) struct Commit {
    pub id: Arc<str>,
    pub parents: Vec<Arc<str>>,
    pub author: String,
    pub email: String,
    /// Milliseconds.
    pub time: i64,
    pub subject: String,
    pub message: String,
    pub refs: Vec<Ref>,
}

pub(super) fn worktree(root: &Path) -> Result<&Path> {
    let repo = Repository::worktree(root).context("No Git worktree")?;
    ensure!(
        files::canonicalize(repo)? == repo
            && !files::symlink_metadata(repo.join(".git"))?.is_symlink(),
        "Git worktree moved"
    );
    Ok(repo)
}

/// Commits that can be reached from others, a page at a time.
pub(in crate::workbench) fn commits(
    root: &Path,
    from: &[Ref],
    skip: usize,
    count: usize,
) -> Result<Vec<Commit>> {
    ahead::reading("commits", root, || {
        let repo = worktree(root)?;
        // Many names share a commit.
        let mut from: BTreeSet<_> = from.iter().map(|name| name.commit.as_str()).collect();
        if from.is_empty() {
            return Ok(vec![]);
        }
        // A command can't be too long. Only a choice of all names has so many.
        if from.len() > 400 {
            from = ["--branches", "--remotes", "--tags"].into();
        }
        let data = output(
            git(repo)
                .args([
                    "log",
                    "-z",
                    "--topo-order",
                    "--decorate=full",
                    "--no-color",
                    "--no-show-signature",
                    "--no-notes",
                    "--no-patch",
                    "--format=%H%x00%P%x00%aN%x00%at%x00%D%x00%s%x00%B%x00%aE",
                ])
                .arg(format!("--max-count={count}"))
                .arg(format!("--skip={skip}"))
                .args(from)
                .arg("--"),
            LIMIT,
        )?;
        parse_commits(&data)
    })
}

fn parse_commits(data: &[u8]) -> Result<Vec<Commit>> {
    let text = String::from_utf8_lossy(data);
    if text.is_empty() {
        return Ok(vec![]);
    }
    let text = text.strip_suffix('\0').unwrap_or(&text);
    let fields: Vec<_> = text.split('\0').collect();
    ensure!(fields.len().is_multiple_of(8), "Incomplete Git history");
    let commit = |fields: &[&str]| {
        let id = oid(fields[0])?;
        let parents = fields[1].split_whitespace();
        let parents = parents.map(|id| Ok(oid(id)?.into()));
        let names = fields[4].split(", ").map(|name| {
            let name = name.strip_prefix("HEAD -> ").unwrap_or(name);
            name.strip_prefix("tag: ").unwrap_or(name)
        });
        let names = names.filter(|name| !name.ends_with("/HEAD"));
        let line = |text: &str| {
            let plain = text.chars().filter(|c| !c.is_control());
            plain.take(512).collect::<String>()
        };
        Ok(Commit {
            parents: parents.collect::<Result<_>>()?,
            author: line(fields[2]),
            email: line(fields[7]),
            time: fields[3].parse::<i64>()?.saturating_mul(1000),
            subject: line(fields[5]),
            message: fields[6].trim().chars().take(8192).collect(),
            refs: names.filter_map(|name| Ref::new(name, &id)).collect(),
            id: id.into(),
        })
    };
    fields.chunks(8).map(commit).collect()
}

/// The commit where two lines of work meet.
pub(in crate::workbench) fn common(root: &Path, one: &str, other: &str) -> Option<String> {
    ahead::reading("common", root, || {
        let repo = worktree(root).ok()?;
        let (one, other) = (oid(one).ok()?, oid(other).ok()?);
        let found = output(git(repo).args(["merge-base", &one, &other]), 256).ok()?;
        oid(std::str::from_utf8(&found).ok()?.trim()).ok()
    })
}

#[derive(Clone, Debug, PartialEq)]
pub(in crate::workbench) struct Changed {
    /// As in the list of changes: `M`, `A`, `D` or `R`.
    pub status: String,
    pub path: PathBuf,
    pub before: PathBuf,
}

/// What a commit changed, compared with one of its parents.
pub(in crate::workbench) fn changed(
    root: &Path,
    commit: &str,
    parent: Option<&str>,
) -> Result<Vec<Changed>> {
    changed_as(root, commit, parent, Some(50))
}

/// The same with how many percent of a renamed file have to stay. Without
/// a number, no file is a renamed one.
pub(super) fn changed_as(
    root: &Path,
    commit: &str,
    parent: Option<&str>,
    similarity: Option<u8>,
) -> Result<Vec<Changed>> {
    ahead::reading("changed", root, || {
        let repo = worktree(root)?;
        let renames = match similarity {
            Some(percent) => format!("--find-renames={percent}%"),
            None => "--no-renames".into(),
        };
        let mut command = git(repo);
        command.args([
            "diff-tree",
            "-r",
            "-z",
            "--name-status",
            &renames,
            "-l1000",
            "--no-commit-id",
            "--no-ext-diff",
            "--no-textconv",
            "--diff-filter=ADMRT",
            "--ignore-submodules=all",
            "--root",
        ]);
        command.args(parent.map(oid).transpose()?).arg(oid(commit)?);
        let data = output(command.arg("--"), LIMIT)?;
        parse_changed(repo, &data)
    })
}

fn parse_changed(repo: &Path, data: &[u8]) -> Result<Vec<Changed>> {
    let mut fields = data.split(|b| *b == 0).filter(|field| !field.is_empty());
    let mut all = vec![];
    while let Some(status) = fields.next() {
        let letter = char::from(status[0]);
        let before = fields.next().context("Missing Git path")?;
        let path = match letter {
            'R' => fields.next().context("Missing Git path")?,
            _ => before,
        };
        let (before, path) = match (told(before), told(path)) {
            (Ok(before), Ok(path)) => (repo.join(before), repo.join(path)),
            _ if lacks_names(repo) => continue,
            (before, path) => (repo.join(before?), repo.join(path?)),
        };
        all.push(Changed {
            status: if letter == 'T' { 'M' } else { letter }.into(),
            path,
            before,
        });
    }
    Ok(all)
}

/// A file as a commit changed it, to compare.
pub(in crate::workbench) fn revision(
    root: &Path,
    file: &Changed,
    commit: &str,
    parent: Option<&str>,
) -> Result<Revision> {
    let repo = worktree(root)?;
    let inside = |path: &Path| -> Result<PathBuf> {
        let path = path.strip_prefix(repo)?;
        Ok(file_path(path.as_os_str().as_encoded_bytes())?.to_owned())
    };
    let (before, path) = (inside(&file.before)?, inside(&file.path)?);
    let parent = parent.map(oid).transpose()?;
    Ok(Revision::of(repo, &before, &path, oid(commit)?, parent))
}

/// A repository with a merge, an old branch and a tag. Its branch and the
/// remote one have a commit each that the other lacks.
#[cfg(any(test, feature = "smoke"))]
pub(in crate::workbench) fn seed(repo: &Path) {
    use super::fixture::run_at;
    let time = std::cell::Cell::new(1_750_000_000);
    let step = |args: &[&str]| {
        time.set(time.get() + 3600);
        run_at(repo, Some(time.get()), args);
    };
    let write = |name: &str, text: &str| {
        let file = repo.join(name);
        files::create_dir_all(file.parent().unwrap()).unwrap();
        files::write(file, text).unwrap();
    };
    let commit = |message: &[&str]| {
        step(&["add", "--all"]);
        let mut args = vec!["commit"];
        args.extend(message.iter().flat_map(|part| ["-m", part]));
        step(&args);
    };
    files::create_dir_all(repo).unwrap();
    step(&["init", "--template=", "-b", "main"]);
    for (name, value) in [
        ("core.autocrlf", "false"),
        ("commit.gpgsign", "false"),
        ("remote.origin.url", "../nowhere"),
        ("remote.origin.fetch", "+refs/heads/*:refs/remotes/origin/*"),
        ("branch.main.remote", "origin"),
        ("branch.main.merge", "refs/heads/main"),
    ] {
        step(&["config", name, value]);
    }
    write("a.txt", "one\n");
    write(
        "src/view/list.rs",
        "fn list() {\n    first();\n    second();\n}\n",
    );
    commit(&["Start"]);
    step(&["branch", "old"]);
    step(&["checkout", "-b", "topic"]);
    write("topic.txt", "topic\n");
    commit(&["Topic"]);
    step(&["checkout", "main"]);
    write("a.txt", "two\n");
    commit(&["Between"]);
    step(&["merge", "--no-ff", "topic", "-m", "Merge topic"]);
    step(&["tag", "v1"]);
    step(&["checkout", "-b", "theirs"]);
    write("remote.txt", "theirs\n");
    commit(&["Remote work"]);
    let remote = "refs/remotes/origin/main";
    step(&["update-ref", remote, "theirs"]);
    step(&["symbolic-ref", "refs/remotes/origin/HEAD", remote]);
    step(&["checkout", "main"]);
    step(&["branch", "-D", "theirs"]);
    files::remove_file(repo.join("a.txt")).unwrap();
    files::rename(repo.join("src/view/list.rs"), repo.join("src/view/rows.rs")).unwrap();
    write("docs/guide/one.md", "One\n");
    commit(&["Local work", "What it is about"]);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(letter: char) -> String {
        letter.to_string().repeat(40)
    }

    #[test]
    fn names_tell_their_kind() -> Result<()> {
        let (a, b, tag) = (id('a'), id('b'), id('c'));
        let text = [
            format!("*\0refs/heads/work\0{a}\0\0refs/remotes/origin/work\0\0"),
            format!(" \0refs/heads/main\0{b}\0\0\0\0"),
            format!(" \0refs/remotes/origin/HEAD\0{b}\0\0\0refs/remotes/origin/main\0"),
            format!(" \0refs/tags/v1\0{tag}\0{b}\0\0\0"),
        ];
        let (refs, upstream, links) = Refs::parse(&text.join("\n"))?;
        let names: Vec<_> = (refs.all.iter())
            .map(|name| (name.name.as_str(), name.kind, name.commit.clone()))
            .collect();
        assert_eq!(
            names,
            [
                ("work", Kind::Branch, a),
                ("main", Kind::Branch, b.clone()),
                ("v1", Kind::Tag, b),
            ]
        );
        assert_eq!(refs.head.unwrap().name, "work");
        assert_eq!(upstream.as_deref(), Some("refs/remotes/origin/work"));
        assert_eq!(
            links["refs/remotes/origin/HEAD"],
            "refs/remotes/origin/main"
        );
        assert!(Refs::parse("* main").is_err());
        Ok(())
    }

    #[test]
    fn commits_keep_parents_names_and_text() -> Result<()> {
        let (a, b, c) = (id('a'), id('b'), id('c'));
        let names = "HEAD -> refs/heads/main, tag: refs/tags/v1, refs/remotes/origin/HEAD";
        let data = format!(
            "{a}\0{b} {c}\0Ada\0{time}\0{names}\0One, two\0One, two\n\nMore\n\0ada@example.com\0{b}\0\0Bo\0{time}\0\0Start\0Start\n\0\0",
            time = 1_700_000_000
        );
        let all = parse_commits(data.as_bytes())?;
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].parents.len(), 2);
        assert_eq!(all[0].message, "One, two\n\nMore");
        assert_eq!(all[0].email, "ada@example.com");
        assert_eq!(all[0].time, 1_700_000_000_000);
        let names: Vec<_> = all[0].refs.iter().map(|name| name.id.as_str()).collect();
        assert_eq!(names, ["refs/heads/main", "refs/tags/v1"]);
        assert!(all[1].parents.is_empty() && all[1].refs.is_empty());
        assert!(parse_commits(b"")?.is_empty());
        assert!(parse_commits(b"abc\0").is_err());
        Ok(())
    }

    #[test]
    fn a_repository_tells_its_history() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let repo = crate::workspace::canonicalize(dir.path())?.join("graph");
        seed(&repo);
        let refs = Refs::load(&repo)?;
        assert_eq!(refs.repo, repo);
        let ids: Vec<_> = refs.all.iter().map(|name| name.id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "refs/heads/main",
                "refs/heads/old",
                "refs/heads/topic",
                "refs/remotes/origin/main",
                "refs/tags/v1",
            ]
        );
        // The remote branch is also the usual one, so it is no other base.
        let current: Vec<_> = refs.current().into_iter().map(|name| name.name).collect();
        assert_eq!(current, ["main", "origin/main"]);
        let subjects = |commits: &[Commit]| {
            let subjects = commits.iter().map(|commit| commit.subject.clone());
            subjects.collect::<Vec<_>>()
        };
        let all = commits(&repo, &refs.current(), 0, 50)?;
        let expected = [
            "Local work",
            "Remote work",
            "Merge topic",
            "Topic",
            "Between",
            "Start",
        ];
        assert_eq!(subjects(&all), expected);
        assert_eq!(
            subjects(&commits(&repo, &refs.current(), 2, 2)?),
            expected[2..4]
        );
        assert_eq!(all[0].message, "Local work\n\nWhat it is about");
        assert_eq!(all[2].refs[0].id, "refs/tags/v1");
        let common = common(&repo, &all[0].id, &all[1].id);
        assert_eq!(common.as_deref(), Some(&*all[2].id));

        let files = changed(&repo, &all[0].id, common.as_deref())?;
        let status: String = files.iter().map(|file| file.status.as_str()).collect();
        assert_eq!(status, "DAR");
        let texts = |file: &Changed, commit: &str, parent: Option<&str>| {
            revision(&repo, file, commit, parent)?.compare()
        };
        let list = files.last().unwrap();
        assert!(list.before.ends_with("list.rs") && list.path.ends_with("rows.rs"));
        let (before, after) = texts(list, &all[0].id, common.as_deref())?;
        assert!(before == after && before.starts_with("fn list"));
        let (before, after) = texts(&files[0], &all[0].id, common.as_deref())?;
        assert_eq!((before.as_str(), after.as_str()), ("two\n", ""));
        // The first commit is compared with nothing.
        let files = changed(&repo, &all[5].id, None)?;
        assert_eq!(files.len(), 2);
        let (before, after) = texts(&files[0], &all[5].id, None)?;
        assert_eq!((before.as_str(), after.as_str()), ("", "one\n"));

        // Without a branch the commit itself is the current one.
        super::super::fixture::run(&repo, &["checkout", "--detach", "v1"]);
        let refs = Refs::load(&repo)?;
        let head = refs.head.unwrap();
        assert_eq!((head.kind, head.name.len()), (Kind::Commit, 7));
        assert_eq!(head.commit, *all[2].id);
        assert!(refs.remote.is_none() && refs.base.is_none());
        assert_eq!(Refs::load(dir.path())?, Refs::default());
        Ok(())
    }

    #[test]
    fn files_keep_the_name_they_had() -> Result<()> {
        let repo = Path::new("repo");
        let data = b"M\0src/a.rs\0R087\0old.md\0docs/new.md\0D\0gone\0T\0link\0";
        let all = parse_changed(repo, data)?;
        let status: Vec<_> = all.iter().map(|file| file.status.as_str()).collect();
        assert_eq!(status, ["M", "R", "D", "M"]);
        assert_eq!(all[1].before, repo.join("old.md"));
        assert_eq!(all[1].path, repo.join("docs/new.md"));
        assert!(parse_changed(repo, b"M\0../up\0").is_err());
        assert!(parse_changed(repo, b"R100\0one\0").is_err());
        Ok(())
    }
}
