//! Submodules are repositories inside of another one, which only keeps the
//! commit of each of them. So their changes are other commits, not texts.
use super::*;
use std::{collections::BTreeMap, sync::Mutex};

/// How Git marks a submodule among the files.
pub(super) const MODE: &str = "160000";

/// The submodule in the worktree, beside the commit that the index has.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Submodule {
    /// Nothing for what is staged, or when the folder is not there.
    pub now: Option<String>,
    /// It has changes that are in no commit.
    pub dirty: bool,
}

/// What Git writes where a file has its text.
pub(super) fn line(commit: &str, dirty: bool) -> String {
    let more = if dirty { "-dirty" } else { "" };
    format!("Subproject commit {commit}{more}\n")
}

impl Submodule {
    /// `state` is the third field of a record of `git status`.
    pub fn read(state: &[u8], staged: bool, path: &Path, index: Option<&Blob>) -> Option<Self> {
        let [b'S', commit, tracked, untracked] = state else {
            return None;
        };
        let now = match commit {
            _ if staged => None,
            b'C' => at(path).ok(),
            _ if files::exists(path) => index.map(|blob| blob.oid.clone()),
            _ => None,
        };
        Some(Self {
            dirty: now.is_some() && [tracked, untracked] != [&b'.', &b'.'],
            now,
        })
    }

    pub fn text(&self) -> Option<String> {
        let now = self.now.as_ref()?;
        Some(line(now, self.dirty))
    }
}

/// The commit that is checked out there.
fn at(path: &Path) -> Result<String> {
    // Without a repository of its own, Git would answer for the one around it.
    ensure!(files::exists(path.join(".git")), "No submodule here");
    let said = output(
        git(path).args(["rev-parse", "--verify", "--quiet", "HEAD"]),
        256,
    )?;
    let oid = said.trim_ascii_end();
    let blob = blob(MODE.as_bytes(), oid)?;
    Ok(blob.context("No commit")?.oid)
}

/// The same for the address of a comparison. It says nothing about a folder
/// that is not there.
pub(super) fn now(repo: &Path, relative: &Path) -> Result<Option<String>> {
    let status = Repository::status(repo, &[relative], Reading::all())?;
    let path = repo.join(relative);
    let mut changes = status.changes.iter();
    let change = changes.find(|change| !change.staged && change.path == path);
    if let Some(change) = change {
        return Ok(change.submodule.as_ref().and_then(Submodule::text));
    }
    let index = Repository::index_entry(repo, relative)?;
    let index = index.filter(|blob| blob.mode == MODE);
    Ok(index.map(|blob| line(&blob.oid, false)))
}

/// The paths in `.gitmodules`.
pub(super) fn paths(root: &Path) -> Vec<PathBuf> {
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

/// The filters of the repositories that were read so far.
static FILTERS: Mutex<BTreeMap<PathBuf, BTreeSet<String>>> = Mutex::new(BTreeMap::new());

pub(super) fn keep_filters(repo: &Path, names: &BTreeSet<String>) {
    let mut all = FILTERS.lock().unwrap();
    if all.get(repo) != Some(names) {
        all.insert(repo.to_owned(), names.clone());
    }
}

/// Git looks into each submodule with a program of its own. That one gets the
/// same options, so they have to turn off the filters of all submodules too.
/// Without any submodule there is nothing to look into.
pub(super) fn filters(repo: &Path) -> Result<Option<BTreeSet<String>>> {
    let (mut open, mut seen) = (paths(repo), BTreeSet::new());
    let mut all = BTreeSet::new();
    while let Some(path) = open.pop() {
        if seen.contains(&path) || !files::exists(path.join(".git")) {
            continue;
        }
        let known = FILTERS.lock().unwrap().get(&path).cloned();
        let names = match known {
            Some(names) => names,
            None => {
                let (_, _, names) = configured_filters(&path)?;
                keep_filters(&path, &names);
                names
            }
        };
        all.extend(names);
        open.extend(paths(&path));
        seen.insert(path);
    }
    Ok((!seen.is_empty()).then_some(all))
}

#[cfg(any(test, feature = "smoke"))]
pub(in crate::workbench) mod fixture {
    use super::super::fixture::run;
    use std::{
        fs,
        path::{Path, PathBuf},
    };

    pub fn write(path: &Path, text: &str) {
        fs::write(path, text).unwrap();
    }

    pub fn commit(root: &Path, text: &str) {
        run(root, &["add", "--all"]);
        run(root, &["commit", "-m", text]);
    }

    /// Put a submodule with two commits into a repository, which knows the
    /// first one of them.
    pub fn add(root: &Path, name: &str) -> PathBuf {
        let inner = root.join(name);
        fs::create_dir(&inner).unwrap();
        run(&inner, &["init", "--template=", "-b", "main"]);
        for (key, value) in [
            ("core.autocrlf", "false"),
            ("user.name", "Somebody"),
            ("user.email", "somebody@example.invalid"),
        ] {
            run(&inner, &["config", key, value]);
        }
        write(&inner.join("inner.txt"), "one\n");
        commit(&inner, "One");
        let entry = format!("[submodule \"{name}\"]\n\tpath = {name}\n\turl = ./{name}\n");
        write(&root.join(".gitmodules"), &entry);
        let url = format!("submodule.{name}.url");
        run(root, &["config", &url, "./nowhere"]);
        commit(root, "With a submodule");
        write(&inner.join("inner.txt"), "two\n");
        commit(&inner, "Two");
        inner
    }
}

#[cfg(test)]
mod tests {
    use super::{super::fixture::run, fixture::*, *};
    use std::fs;
    use tool::tests::repo;

    fn list(root: &Path) -> Vec<Change> {
        let git = Repository::load(root);
        assert!(git.error.is_none(), "{git:?}");
        git.changes
    }

    fn only(root: &Path) -> Change {
        let mut all = list(root);
        assert_eq!(all.len(), 1, "{all:?}");
        all.remove(0)
    }

    fn head(root: &Path) -> String {
        at(root).unwrap()
    }

    #[test]
    fn a_submodule_changes_with_its_commit() {
        let (_folder, root, tool) = repo();
        write(&root.join("a.txt"), "a\n");
        let inner = add(&root, "lib");
        let (old, new) = (tree(&root), head(&inner));
        let change = only(&root);
        assert_eq!((change.status.as_str(), change.staged), ("M", false));
        assert!(change.is_submodule() && change.path == inner);
        let sides = |old: &str, new: &str| (line(old, false), format!("Subproject commit {new}\n"));
        assert_eq!(change.compare(None).unwrap(), sides(&old, &new));
        assert!(change.open_path().is_err() && change.partial_review(&root).is_err());

        // What is in no commit yet shows too.
        write(&inner.join("more.txt"), "more\n");
        let dirty = format!("{new}-dirty");
        assert_eq!(only(&root).compare(None).unwrap(), sides(&old, &dirty));
        assert_ne!(only(&root), change);

        tool.add(std::slice::from_ref(&inner), false).unwrap();
        let all = list(&root);
        let staged: Vec<_> = all.iter().map(|change| change.staged).collect();
        assert_eq!(staged, [true, false]);
        assert_eq!(all[0].compare(None).unwrap(), sides(&old, &new));
        assert_eq!(all[1].compare(None).unwrap(), sides(&new, &dirty));
        assert_eq!(
            all[0].head_text(Encoding::Utf8).unwrap(),
            Some(line(&old, false))
        );

        fs::remove_file(inner.join("more.txt")).unwrap();
        tool.unstage(Some(std::slice::from_ref(&inner))).unwrap();
        assert!(!only(&root).staged);
        tool.restore_submodules(std::slice::from_ref(&inner))
            .unwrap();
        assert!(list(&root).is_empty());
        assert_eq!(head(&inner), old);
    }

    /// The commit that the last commit has for the submodule.
    fn tree(root: &Path) -> String {
        let entry = Revision::tree_entry(root, "HEAD", Path::new("lib")).unwrap();
        entry.unwrap().oid
    }

    #[test]
    fn the_addresses_of_both_sides_can_be_read() {
        let (_folder, root, _) = repo();
        let inner = add(&root, "lib");
        let read = |uri: &Option<String>| {
            let (version, path) = versions::Version::parse(uri.as_ref()?)?;
            assert!(version.exists(&root, &path).unwrap());
            match version.read(&root, &path, Encoding::Utf8).unwrap() {
                versions::Content::Text(text, _) => Some(text),
                versions::Content::Data => None,
            }
        };
        let (old, new) = (line(&tree(&root), false), line(&head(&inner), false));
        let change = only(&root);
        let [before, after] = change.addresses();
        assert_eq!(
            [read(&before), read(&after)],
            [Some(old), Some(new.clone())]
        );
        let mark = change.mark();
        write(&inner.join("inner.txt"), "three\n");
        assert_ne!(only(&root).mark(), mark);
        commit(&root, "Moved");
        run(&inner, &["checkout", "-q", "--", "."]);
        assert!(list(&root).is_empty());
        // The address says what is there now, although nothing changed.
        assert_eq!(read(&after), Some(new));
    }

    #[test]
    fn a_setting_leaves_submodules_out() {
        let (_folder, root, tool) = repo();
        let inner = add(&root, "lib");
        let without = Reading {
            submodules: false,
            ..Default::default()
        };
        let count = |reading| Repository::load_as(&root, reading).changes.len();
        assert_eq!((count(without), count(Reading::default())), (0, 1));
        tool.add(&[inner], false).unwrap();
        assert_eq!((count(without), count(Reading::default())), (0, 1));
    }

    #[test]
    fn one_that_is_gone_or_broken_does_not_hide_the_others() {
        let (_folder, root, _) = repo();
        write(&root.join("a.txt"), "a\n");
        let inner = add(&root, "lib");
        write(&root.join("a.txt"), "b\n");
        assert_eq!(list(&root).len(), 2);
        // Git can't read this one, and says no more about it.
        write(&inner.join(".git").join("index"), "no index");
        let names = |all: Vec<Change>| -> Vec<_> {
            all.iter()
                .map(|change| ground::part(&root, change.path.strip_prefix(&root).unwrap()))
                .collect()
        };
        assert!(names(list(&root)).contains(&"a.txt".into()));
        fs::remove_dir_all(&inner).unwrap();
        let all = list(&root);
        let gone = all.iter().find(|change| change.path == inner).unwrap();
        assert_eq!(gone.status, "D");
        let old = line(&tree(&root), false);
        assert_eq!(gone.compare(None).unwrap(), (old, String::new()));
        assert_eq!(gone.addresses()[1], None);
    }

    #[test]
    fn filters_of_a_submodule_do_not_run() {
        let (_folder, root, _) = repo();
        let inner = add(&root, "lib");
        let ran = root.join("ran.txt");
        write(&inner.join(".gitattributes"), "*.txt filter=own\n");
        commit(&inner, "Attributes");
        let command = format!(
            "echo x >> '{}'; cat",
            ran.display().to_string().replace('\\', "/")
        );
        run(&inner, &["config", "filter.own.clean", &command]);
        write(&inner.join("inner.txt"), "own\n");
        let change = list(&root).remove(0);
        assert!(change.submodule.unwrap().dirty && !ran.exists());
        assert!(filters(&root).unwrap().unwrap().contains("own"));
    }

    #[test]
    fn commits_list_their_submodules() {
        let (_folder, root, _) = repo();
        let inner = add(&root, "lib");
        let old = tree(&root);
        commit(&root, "Moved");
        let head = |name: &str| {
            let raw = output(git(&root).args(["rev-parse", name]), 256).unwrap();
            String::from_utf8(raw).unwrap().trim().to_owned()
        };
        let (now, before) = (head("HEAD"), head("HEAD~"));
        let files = graph::changed(&root, &now, Some(&before)).unwrap();
        assert_eq!(files.len(), 1);
        assert_eq!((files[0].status.as_str(), &files[0].path), ("M", &inner));
        let revision = graph::revision(&root, &files[0], &now, Some(&before)).unwrap();
        let new = line(&at(&inner).unwrap(), false);
        assert_eq!(revision.compare().unwrap(), (line(&old, false), new));
    }
}
