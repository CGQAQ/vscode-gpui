//! What a new worktree gets besides its commit: folders that it shares with
//! the repository, and copies of files that Git ignores.
use super::{tool::*, *};
use ignore::gitignore::{Gitignore, GitignoreBuilder};
use std::{
    collections::{BTreeSet, HashSet},
    ffi::OsStr,
    io,
};

/// The settings for it. Both have patterns as in a `.gitignore`.
#[derive(Clone, Debug, Default)]
pub(in crate::workbench) struct Wanted {
    pub copied: Vec<String>,
    pub shared: Vec<String>,
}

/// How many of them it did not get, and why.
#[derive(Debug, Default)]
pub(in crate::workbench) struct Missed {
    pub copies: Vec<String>,
    pub links: Vec<String>,
}

/// Patterns that say which of the ignored files are meant.
struct Patterns(Gitignore);

impl Patterns {
    /// Nothing if there are none.
    fn new(lines: &[String], any_case: bool) -> Option<Self> {
        let mut all = GitignoreBuilder::new("");
        all.case_insensitive(any_case).ok()?;
        // Each is one line, or it could take back what others say.
        for line in lines.iter().filter(|line| !line.contains(['\r', '\n'])) {
            // Git also goes on after a pattern that it can't read.
            let _ = all.add_line(None, line);
        }
        let all = all.build().ok()?;
        (!all.is_empty()).then_some(Self(all))
    }

    /// Folders have a slash at the end. What says that a folder is meant also
    /// decides about all in it, as in Git.
    fn mean(&self, path: &str) -> bool {
        let name = path.trim_end_matches('/');
        let whole = (name.len(), name.len() < path.len());
        let above = name.match_indices('/').map(|(at, _)| (at, true));
        let mut parts = above.chain([whole]);
        parts.any(|(end, is_folder)| self.0.matched(&name[..end], is_folder).is_ignore())
    }
}

/// The folders around a path in a repository, from the outside to the inside.
/// Each has its slash.
fn around(path: &str) -> impl Iterator<Item = &str> {
    let inner = path.trim_end_matches('/').match_indices('/');
    inner.map(|(at, _)| &path[..=at])
}

/// The folders for a link: Git ignores them, the patterns mean them, and
/// nothing in them belongs to a commit. Those in another one go with it.
fn shares(candidates: &[String], whole: &HashSet<&str>) -> Vec<String> {
    let is_whole =
        |folder: &str| whole.contains(folder) || around(folder).any(|above| whole.contains(above));
    let all: BTreeSet<_> = candidates.iter().map(String::as_str).collect();
    let all: BTreeSet<_> = all.into_iter().filter(|folder| is_whole(folder)).collect();
    let is_inside = |folder: &str| around(folder).any(|above| all.contains(above));
    let tops = all.iter().filter(|folder| !is_inside(folder));
    tops.map(|folder| folder.trim_end_matches('/').to_owned())
        .collect()
}

/// The files to copy. A folder that Git ignores as a whole is one of them if
/// all its files are meant.
fn copies(
    ignored: &[String],
    whole: &HashSet<&str>,
    tracked: &[String],
    shared: &[String],
    patterns: &Patterns,
) -> Vec<String> {
    let shared: HashSet<_> = shared.iter().map(|folder| format!("{folder}/")).collect();
    let files: HashSet<_> = tracked.iter().map(String::as_str).collect();
    let folders: HashSet<_> = tracked.iter().flat_map(|file| around(file)).collect();
    // What belongs to the commit stays as it is.
    let is_free = |file: &str| {
        !files.contains(file.trim_end_matches('/'))
            && !folders.contains(&*format!("{}/", file.trim_end_matches('/')))
            && !around(file).any(|above| files.contains(above.trim_end_matches('/')))
    };
    let holder = |file: &str| {
        around(file)
            .find(|above| whole.contains(above))
            .map(str::len)
    };
    let (mut meant, mut parted) = (vec![], HashSet::new());
    for file in ignored {
        let is_shared = around(file).any(|above| shared.contains(above));
        if patterns.mean(file) && !is_shared && is_free(file) {
            meant.push(file);
        } else if let Some(end) = holder(file) {
            parted.insert(&file[..end]);
        }
    }
    let mut found = BTreeSet::new();
    for file in meant {
        let folder = holder(file).map(|end| &file[..end]);
        let folder = folder.filter(|folder| !parted.contains(folder));
        found.insert(folder.unwrap_or(file).trim_end_matches('/').to_owned());
    }
    found.into_iter().collect()
}

/// Make a link in the worktree, unless something is there.
fn share(root: &Path, tree: &Path, folder: &str) -> Result<()> {
    let (from, to) = (root.join(folder), tree.join(folder));
    if files::canonicalize(tree)?.starts_with(files::canonicalize(&from)?) {
        return Ok(());
    }
    let is_gone = |error: &io::Error| error.kind() == io::ErrorKind::NotFound;
    let mut above = tree.to_owned();
    let names = folder.rsplit_once('/').map_or("", |(above, _)| above);
    for name in names.split('/').filter(|name| !name.is_empty()) {
        above.push(name);
        match files::symlink_metadata(&above) {
            // Through a link it would end up in another place.
            Ok(meta) => ensure!(meta.is_dir(), "{} is no folder.", remote::label(&above)),
            Err(error) if is_gone(&error) => break,
            Err(error) => return Err(error.into()),
        }
    }
    match files::symlink_metadata(&to) {
        Ok(_) => return Ok(()),
        Err(error) if is_gone(&error) => {}
        Err(error) => return Err(error.into()),
    }
    if let Some(above) = to.parent() {
        files::create_dir_all(above)?;
    }
    Ok(files::link_folder(&from, &to)?)
}

impl Tool {
    fn list(&self, more: &[&str]) -> Done<Vec<String>> {
        let mut args = vec!["ls-files", "-z"];
        args.extend(more);
        let text = self.run(&args)?;
        let names = text.split('\0').filter(|name| !name.is_empty());
        Ok(names.map(str::to_owned).collect())
    }

    /// Those that Git itself ignores, and not only all that is in them.
    fn are_ignored(&self, folders: &[String]) -> Done<Vec<String>> {
        let args = ["check-ignore", "--no-index", "-z", "--stdin"].map(OsStr::new);
        let text = match self.bytes(&args, Some(folders.join("\0").as_bytes()), false) {
            // It fails if there is none.
            Err(error) if error.stderr.trim().is_empty() => return Ok(vec![]),
            done => done?,
        };
        let text = String::from_utf8_lossy(&text);
        let names = text.split('\0').filter(|name| !name.is_empty());
        Ok(names.map(str::to_owned).collect())
    }

    /// Bring what a new worktree should have. The repository stays as it is.
    pub fn furnish(&self, tree: &Path, wanted: &Wanted) -> Done<Missed> {
        let any_case = self.run(&["config", "--type=bool", "core.ignorecase"]);
        let any_case = any_case.is_ok_and(|value| value.trim() == "true");
        let patterns = |lines: &[String]| Patterns::new(lines, any_case);
        let (copied, shared) = (patterns(&wanted.copied), patterns(&wanted.shared));
        let mut missed = Missed::default();
        if copied.is_none() && shared.is_none() {
            return Ok(missed);
        }
        let own = ["--others", "--ignored", "--exclude-standard"];
        let ignored = self.list(&own)?;
        if ignored.is_empty() {
            return Ok(missed);
        }
        let whole = |more: &[&str]| self.list(&[&own[..], &["--directory"], more].concat());
        let is_folder = |name: &&str| name.ends_with('/');

        let mut linked = vec![];
        if let Some(patterns) = shared {
            let meant = ignored.iter().flat_map(|file| around(file));
            let meant: BTreeSet<_> = meant.filter(|folder| patterns.mean(folder)).collect();
            let meant: Vec<_> = meant.into_iter().map(str::to_owned).collect();
            if !meant.is_empty() {
                let whole = whole(&[])?;
                let whole = whole.iter().map(String::as_str).filter(is_folder);
                let folders = shares(&self.are_ignored(&meant)?, &whole.collect());
                for folder in folders {
                    match share(self.top(), tree, &folder) {
                        Ok(()) => linked.push(folder),
                        Err(error) => missed.links.push(format!("{folder}: {error:#}")),
                    }
                }
            }
        }
        if let Some(patterns) = copied {
            let whole = whole(&["--no-empty-directory"])?;
            let whole = whole.iter().map(String::as_str).filter(is_folder);
            let tracked = self.elsewhere(tree)?.list(&[])?;
            let names = copies(&ignored, &whole.collect(), &tracked, &linked, &patterns);
            missed.copies = files::bring(self.top(), tree, &names)
                .map_err(|error| Failure::new(String::new(), error.to_string()))?;
        }
        Ok(missed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fixture::run;
    use std::fs;
    use tool::tests::repo;

    fn owned(texts: &[&str]) -> Vec<String> {
        texts.iter().copied().map(str::to_owned).collect()
    }

    #[test]
    fn patterns_are_read_as_in_a_gitignore() {
        let new = |lines: &[&str], any_case| Patterns::new(&owned(lines), any_case);
        assert!(new(&[], false).is_none());
        assert!(new(&["# only a comment", "", "a\n!b"], false).is_none());
        let some = new(
            &[".env*", "!.env.example", "/build/", "node_modules/"],
            false,
        )
        .unwrap();
        for path in [".env", "app/.env.local", "build/out/a.o", "build/"] {
            assert!(some.mean(path), "{path}");
        }
        assert!(some.mean("app/node_modules/left/index.js"));
        for path in [
            ".env.example",
            "app/build/a.o",
            "build",
            "node_modules",
            ".ENV",
        ] {
            assert!(!some.mean(path), "{path}");
        }
        // Nothing comes back from a folder that is meant.
        let back = new(&["out/", "!out/keep.txt"], false).unwrap();
        assert!(back.mean("out/keep.txt"));
        assert!(new(&[".env"], true).unwrap().mean(".ENV"));
    }

    #[test]
    fn a_whole_folder_is_one_copy() {
        let ignored = owned(&[
            ".env",
            "app/.env",
            "dist/a.js",
            "dist/sub/b.js",
            "logs/a.log",
            "logs/keep.env",
            "node_modules/one/index.js",
            "taken/x/.env",
        ]);
        let whole = HashSet::from(["dist/", "logs/", "node_modules/"]);
        let tracked = owned(&["app/main.rs", "taken/x"]);
        let find = |lines: &[&str], shared: &[&str]| {
            let patterns = Patterns::new(&owned(lines), false).unwrap();
            copies(&ignored, &whole, &tracked, &owned(shared), &patterns)
        };
        // A file of the commit has the place of the last one.
        assert_eq!(find(&[".env", "dist/"], &[]), [".env", "app/.env", "dist"]);
        assert_eq!(find(&["*.env"], &[]), [".env", "app/.env", "logs/keep.env"]);
        assert_eq!(find(&["*.js"], &[]), ["dist", "node_modules"]);
        assert_eq!(find(&["*.js"], &["node_modules"]), ["dist"]);
        assert_eq!(find(&["nothing"], &[]), [""; 0]);
    }

    #[test]
    fn a_worktree_gets_its_files() {
        let (dir, root, git) = repo();
        let base = crate::workspace::canonicalize(dir.path()).unwrap();
        for (name, text) in [
            (".gitignore", ".env\nnode_modules/\ncache/\n*.log\n"),
            ("src/main.rs", "fn main() {}\n"),
            (".env", "KEY=1\n"),
            ("web/page.html", "<p>\n"),
            ("web/.env", "KEY=2\n"),
            ("web/node_modules/left/index.js", "left\n"),
            ("cache/one", "1\n"),
            ("cache/deep/two", "2\n"),
            ("a.log", "log\n"),
            ("untracked.txt", "mine\n"),
        ] {
            fs::create_dir_all(root.join(name).parent().unwrap()).unwrap();
            fs::write(root.join(name), text).unwrap();
        }
        run(&root, &["add", ".gitignore", "src", "web/page.html"]);
        run(&root, &["commit", "-m", "First"]);
        let tree = base.join("tree one");
        git.add_worktree(&tree, Some("one"), "HEAD").unwrap();
        let nothing = git.furnish(&tree, &Wanted::default()).unwrap();
        assert!(
            nothing.copies.is_empty() && nothing.links.is_empty() && !tree.join(".env").exists()
        );

        let wanted = Wanted {
            copied: owned(&[".env", "cache/", "node_modules/", "untracked.txt"]),
            shared: owned(&["node_modules/"]),
        };
        // Whatever is there stays.
        fs::write(tree.join(".env"), "KEY=own\n").unwrap();
        for _ in 0..2 {
            let missed = git.furnish(&tree, &wanted).unwrap();
            assert!(
                missed.copies.is_empty() && missed.links.is_empty(),
                "{missed:?}"
            );
        }
        let read = |name: &str| fs::read_to_string(tree.join(name)).unwrap();
        assert_eq!([read(".env"), read("web/.env")], ["KEY=own\n", "KEY=2\n"]);
        assert_eq!([read("cache/one"), read("cache/deep/two")], ["1\n", "2\n"]);
        assert!(!tree.join("a.log").exists() && !tree.join("untracked.txt").exists());
        let modules = tree.join("web/node_modules");
        assert!(fs::symlink_metadata(&modules).unwrap().is_symlink());
        assert_eq!(read("web/node_modules/left/index.js"), "left\n");
        assert_eq!(run(&tree, &["status", "--porcelain"]), "");

        // Removing it leaves the shared folder alone.
        git.remove_worktree(&tree, false).unwrap();
        assert!(!tree.exists());
        let left = root.join("web/node_modules/left/index.js");
        assert_eq!(fs::read_to_string(left).unwrap(), "left\n");

        // Nothing goes through a file that has the place of a folder.
        let other = base.join("other");
        git.add_worktree(&other, Some("two"), "HEAD").unwrap();
        fs::remove_dir_all(other.join("web")).unwrap();
        fs::write(other.join("web"), "a file").unwrap();
        let missed = git.furnish(&other, &wanted).unwrap();
        assert_eq!(
            (missed.links.len(), missed.copies.len()),
            (1, 2),
            "{missed:?}"
        );
        assert!(missed.links[0].starts_with("web/node_modules: "));
        assert_eq!(fs::read_to_string(other.join("cache/one")).unwrap(), "1\n");

        // A worktree in an ignored folder does not get itself.
        let inner = root.join("cache/tree");
        git.add_worktree(&inner, Some("three"), "HEAD").unwrap();
        let shared = Wanted {
            copied: vec![],
            shared: owned(&["cache/"]),
        };
        let missed = git.furnish(&inner, &shared).unwrap();
        assert!(missed.links.is_empty() && !inner.join("cache").exists());
    }
}
