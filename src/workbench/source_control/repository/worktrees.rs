//! Other folders with a checkout of the same repository.
use super::{tool::*, *};
use std::{ffi::OsStr, io};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(in crate::workbench) struct Worktree {
    pub path: PathBuf,
    pub commit: String,
    /// The full name of the branch, or nothing if only a commit is checked out.
    pub branch: String,
    /// The first line of the message of the commit.
    pub subject: String,
    /// The folder that the repository itself is in.
    pub main: bool,
}

/// Paths as the rest of the app writes them.
fn own_path(root: &Path, path: &str) -> PathBuf {
    let path = ground::named(root, path);
    match remote::is(&path) {
        // This also knows the names that lead there.
        true => files::canonicalize(&path).unwrap_or(path),
        false => crate::workspace::normalize(path.components().collect()),
    }
}

fn parse(root: &Path, text: &str) -> Vec<Worktree> {
    let mut all: Vec<Worktree> = vec![];
    for line in text.lines() {
        let (key, value) = line.split_once(' ').unwrap_or((line, ""));
        if key == "worktree" {
            all.push(Worktree {
                path: own_path(root, value),
                main: all.is_empty(),
                ..Default::default()
            });
            continue;
        }
        let Some(tree) = all.last_mut() else { continue };
        match key {
            "HEAD" => tree.commit = value.into(),
            "branch" => tree.branch = value.into(),
            _ => {}
        }
    }
    all
}

/// The words that Git has put between quotes.
fn quoted(text: &str) -> impl Iterator<Item = &str> {
    text.split('\'').skip(1).step_by(2)
}

/// The branch and the folder that already has it.
pub(in crate::workbench) fn used_by(root: &Path, error: &Failure) -> Option<(String, PathBuf)> {
    let line = (error.stderr.lines()).find(|line| {
        line.contains("is already used by worktree at")
            || line.contains("is already checked out at")
    })?;
    let mut words = quoted(line);
    Some((words.next()?.to_owned(), own_path(root, words.next()?)))
}

impl Worktree {
    pub fn name(&self) -> String {
        let name = self.path.file_name().unwrap_or(self.path.as_os_str());
        name.to_string_lossy().into_owned()
    }
}

impl Tool {
    /// The first one is where the repository itself is.
    pub fn worktrees(&self) -> Done<Vec<Worktree>> {
        let mut all = parse(self.top(), &self.run(&["worktree", "list", "--porcelain"])?);
        let known = |tree: &&Worktree| tree.commit.bytes().any(|byte| byte != b'0');
        let commits: Vec<_> = (all.iter().filter(known))
            .map(|tree| tree.commit.clone())
            .collect();
        if commits.is_empty() {
            return Ok(all);
        }
        let mut args = vec!["log", "--no-walk=unsorted", "--format=%H %s"];
        args.extend(commits.iter().map(String::as_str));
        let text = self.run(&args)?;
        let subjects = text.lines().filter_map(|line| line.split_once(' '));
        for (commit, subject) in subjects {
            for tree in all.iter_mut().filter(|tree| tree.commit == commit) {
                tree.subject = subject.into();
            }
        }
        Ok(all)
    }

    /// Check out `from` in a new folder, with a new branch if it has a name.
    pub fn add_worktree(&self, path: &Path, branch: Option<&str>, from: &str) -> Done {
        let mut args = vec![OsStr::new("worktree"), OsStr::new("add")];
        if let Some(branch) = branch {
            args.extend([OsStr::new("-b"), OsStr::new(self.named(branch)?)]);
        }
        args.extend([
            OsStr::new("--"),
            path.as_os_str(),
            OsStr::new(self.named(from)?),
        ]);
        self.bytes(&args, None, false).map(|_| ()).map_err(|error| {
            if used_by(self.top(), &error).is_some() {
                error.because(Reason::InWorktree)
            } else {
                error
            }
        })
    }

    pub fn remove_worktree(&self, path: &Path, force: bool) -> Done {
        let mut args = vec![OsStr::new("worktree"), OsStr::new("remove")];
        if force {
            args.push(OsStr::new("--force"));
        }
        args.extend([OsStr::new("--"), path.as_os_str()]);
        self.bytes(&args, None, false).map_err(|error| {
            if (error.stderr).contains("contains modified or untracked files, use --force") {
                error.because(Reason::HasChanges)
            } else {
                error
            }
        })?;
        let _ = clear(path);
        Ok(())
    }
}

/// On Windows Git leaves links to folders where they are. Whatever they lead
/// to stays, and so does a folder with a file in it.
fn clear(folder: &Path) -> io::Result<()> {
    for entry in files::read_dir(folder)? {
        let path = entry.path();
        if entry.is_link() {
            files::remove_link(&path)?;
        } else if entry.is_dir() {
            clear(&path)?;
        }
    }
    files::remove_dir(folder)
}

#[cfg(test)]
mod tests {
    use super::*;
    use fixture::run;
    use std::fs;
    use tool::tests::repo;

    #[test]
    fn adds_lists_and_removes_worktrees() {
        let (dir, root, git) = repo();
        fs::write(root.join("a.txt"), "one\n").unwrap();
        run(&root, &["add", "-A"]);
        run(&root, &["commit", "-m", "First one"]);
        run(&root, &["branch", "topic"]);
        let base = crate::workspace::canonicalize(dir.path()).unwrap();
        let [topic, fresh, loose] = ["my topic", "fresh", "loose"].map(|name| base.join(name));
        git.add_worktree(&topic, None, "topic").unwrap();
        git.add_worktree(&fresh, Some("new/fresh"), "HEAD").unwrap();
        let head = run(&root, &["rev-parse", "HEAD"]);
        git.add_worktree(&loose, None, &head).unwrap();
        let all = git.worktrees().unwrap();
        let shown: Vec<_> = (all.iter())
            .map(|tree| (tree.path.clone(), tree.branch.as_str(), tree.main))
            .collect();
        assert_eq!(shown[0], (root.clone(), "refs/heads/main", true));
        assert!(shown.contains(&(topic.clone(), "refs/heads/topic", false)));
        assert!(shown.contains(&(fresh.clone(), "refs/heads/new/fresh", false)));
        assert!(shown.contains(&(loose, "", false)));
        assert!(all.iter().any(|tree| tree.name() == "my topic"));
        assert!(all.iter().all(|tree| tree.subject == "First one"));

        let again = git.add_worktree(&base.join("x"), None, "topic");
        let error = again.unwrap_err();
        assert_eq!(error.reason, Reason::InWorktree);
        assert_eq!(
            used_by(&root, &error),
            Some(("topic".into(), topic.clone()))
        );
        assert!(git.add_worktree(&base.join("x"), None, "--force").is_err());

        fs::write(topic.join("new.txt"), "kept").unwrap();
        let error = git.remove_worktree(&topic, false).unwrap_err();
        assert_eq!(error.reason, Reason::HasChanges);
        assert!(topic.join("new.txt").exists());
        git.remove_worktree(&topic, true).unwrap();
        git.remove_worktree(&fresh, false).unwrap();
        assert!(!topic.exists() && !fresh.exists());
        assert_eq!(git.worktrees().unwrap().len(), 2);
    }

    #[test]
    fn a_repository_without_commits_has_one_worktree() {
        let (_dir, root, git) = repo();
        let all = git.worktrees().unwrap();
        assert_eq!(all.len(), 1);
        assert_eq!((&all[0].path, all[0].main), (&root, true));
    }
}
