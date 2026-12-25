//! What the list of changes will look like after a command of Git, so that it
//! can show it before Git has read a large repository again.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::workbench) enum Move {
    Stage,
    Unstage,
    Discard,
}

impl Repository {
    /// Show what Git has done to these files.
    pub fn foresee(&mut self, step: Move, paths: &[PathBuf]) {
        let paths: BTreeSet<_> = paths.iter().collect();
        let staged = step == Move::Unstage;
        let all = std::mem::take(&mut self.changes);
        let (moved, mut rest): (Vec<_>, Vec<_>) = (all.into_iter())
            .partition(|change| change.staged == staged && paths.contains(&change.path));
        self.foreseen |= !moved.is_empty();
        if step != Move::Discard {
            let known: BTreeSet<_> = (rest.iter())
                .filter(|change| change.staged != staged)
                .map(|change| change.path.clone())
                .collect();
            let moved = moved.into_iter().flat_map(Change::turned);
            rest.extend(moved.filter(|change| !known.contains(&change.path)));
        }
        self.changes = rest;
        self.sort();
    }

    /// Show that a commit has taken what was staged, and all others that are
    /// tracked, or even the new ones.
    pub fn foresee_commit(&mut self, tracked: bool, new: bool) {
        let before = self.changes.len();
        self.changes.retain(|change| {
            let is_new = change.is_untracked();
            !(change.staged || change.conflict || (tracked && !is_new) || (new && is_new))
        });
        self.foreseen |= self.changes.len() != before;
    }

    pub(super) fn sort(&mut self) {
        self.changes
            .sort_by(|a, b| b.staged.cmp(&a.staged).then_with(|| a.path.cmp(&b.path)));
    }
}

impl Change {
    /// The same change in the other group.
    fn turned(mut self) -> Vec<Self> {
        self.staged = !self.staged;
        if self.staged {
            if self.conflict {
                self.status = "M".into();
            } else if self.status == "U" {
                self.status = "A".into();
            }
            self.conflict = false;
            return vec![self];
        }
        // Git only finds a new name again once the file is staged.
        let old = self.from.take().filter(|_| self.status == "R");
        let old = old.map(|path| Self {
            path,
            status: "D".into(),
            ..self.clone()
        });
        if matches!(self.status.as_str(), "A" | "R" | "C") {
            self.status = "U".into();
        }
        std::iter::once(self).chain(old).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fixture::{put, run};
    use std::fs;

    /// Where each file stands, and with which letter.
    fn list(git: &Repository) -> Vec<String> {
        let changes = git.changes.iter();
        changes
            .map(|change| {
                let sign = if change.staged { "+" } else { "" };
                let file = change.path.file_name().unwrap().to_string_lossy();
                format!("{sign}{} {file}", change.status)
            })
            .collect()
    }

    #[test]
    fn the_list_is_what_git_says_later() {
        let dir = tempfile::tempdir().unwrap();
        let root = crate::workspace::canonicalize(dir.path()).unwrap();
        run(&root, &["init", "--template=", "-b", "main"]);
        for file in ["both", "changed", "deleted", "old"] {
            put(&root, file, &format!("{file} has\nsome lines\n").repeat(9));
        }
        run(&root, &["add", "."]);
        run(&root, &["commit", "-qm", "one"]);
        put(&root, "both", "1");
        run(&root, &["add", "both"]);
        run(&root, &["mv", "old", "moved"]);
        put(&root, "both", "2");
        put(&root, "changed", "1");
        put(&root, "new", "1");
        fs::remove_file(root.join("deleted")).unwrap();

        let paths = |git: &Repository, staged| -> Vec<PathBuf> {
            let changes = git.changes.iter().filter(|change| change.staged == staged);
            changes.map(|change| change.path.clone()).collect()
        };
        let mut git = Repository::load(&root);
        let before = list(&git);
        let some = paths(&git, false);
        git.foresee(Move::Stage, &some);
        assert!(git.foreseen);
        run(&root, &["add", "-A", "both", "changed", "deleted", "new"]);
        let mut later = Repository::load(&root);
        assert_eq!(list(&git), list(&later));
        assert_ne!(list(&git), before);

        let some = paths(&later, true);
        later.foresee(Move::Unstage, &some);
        run(&root, &["reset", "-q"]);
        assert_eq!(list(&later), list(&Repository::load(&root)));

        later.foresee(Move::Discard, &[root.join("new"), root.join("both")]);
        assert_eq!(list(&later), ["M changed", "D deleted", "U moved", "D old"]);

        let mut git = Repository::load(&root);
        git.foresee(Move::Stage, &[root.join("both")]);
        git.foresee_commit(false, false);
        assert_eq!(list(&git).len(), 5);
        git.foresee_commit(true, false);
        assert_eq!(list(&git), ["U moved", "U new"]);
        git.foresee_commit(true, true);
        assert!(git.changes.is_empty());
    }
}
