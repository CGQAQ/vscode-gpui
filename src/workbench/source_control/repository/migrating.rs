//! Changes that go from one worktree to another one.
use super::*;
use tool::{Done, Failure, Tool};

impl Tool {
    /// Take the changes of another worktree. If they don't fit here, they are
    /// back there in the end.
    pub fn take_changes(&self, from: &Path, name: &str) -> Done {
        let there = self.elsewhere(from)?;
        let before = there.stashes()?.len();
        there.stash(name, true, false)?;
        // All worktrees share their stashes. Without a new one there was
        // nothing to take, and the last one belongs to somebody else.
        let stashes = there.stashes()?;
        let Some(stash) = stashes.first().filter(|_| stashes.len() > before) else {
            return Ok(());
        };
        let done = self.unstash(stash, true);
        if done.is_err() {
            there.put_back(stash).map_err(|error| {
                let text = format!(
                    "The changes of the worktree are in the stash \"{}\" now. {}",
                    stash.text,
                    error.text()
                );
                Failure::new(String::new(), text)
            })?;
        }
        done
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fixture::run;
    use std::fs;
    use tool::{Reason, tests::repo};

    #[test]
    fn changes_move_between_worktrees_or_stay() {
        let (folder, root, git) = repo();
        let write = |root: &Path, name: &str, text: &str| fs::write(root.join(name), text).unwrap();
        write(&root, "one", "start\n");
        write(&root, "two", "start\n");
        run(&root, &["add", "--all"]);
        run(&root, &["commit", "-m", "start"]);
        let tree = folder.path().join("tree");
        let path = tree.to_str().unwrap();
        run(&root, &["worktree", "add", path, "-b", "side"]);
        let read = |root: &Path, name: &str| fs::read_to_string(root.join(name)).unwrap();
        let status = |root: &Path| run(root, &["status", "--porcelain"]);

        // The stash of somebody else is not taken for the changes.
        write(&root, "one", "aside\n");
        git.stash("mine", false, false).unwrap();
        git.take_changes(&tree, "migration:side-main").unwrap();
        assert_eq!(
            (status(&root), git.stashes().unwrap().len()),
            ("".into(), 1)
        );

        write(&tree, "one", "tree\n");
        write(&tree, "new", "new\n");
        git.take_changes(&tree, "migration:side-main").unwrap();
        assert_eq!(
            (read(&root, "one"), read(&root, "new")),
            ("tree\n".into(), "new\n".into())
        );
        assert_eq!(
            (status(&tree), git.stashes().unwrap().len()),
            ("".into(), 1)
        );

        // Both have changed this file in a commit or not.
        run(&root, &["add", "--all"]);
        run(&root, &["commit", "-m", "main"]);
        write(&tree, "one", "other\n");
        write(&tree, "two", "staged\n");
        run(&tree, &["add", "two"]);
        let error = git.take_changes(&tree, "migration:side-main").unwrap_err();
        assert_eq!(error.reason, Reason::StashConflict);
        assert!(read(&root, "one").contains("<<<<<<<"));
        // The worktree has its changes again, with what was staged.
        assert_eq!(status(&tree), "M one\nM  two");
        assert_eq!(
            (read(&tree, "one"), git.stashes().unwrap().len()),
            ("other\n".into(), 1)
        );
    }
}
