//! Which group shows a change, and which changes count.
use super::*;
use crate::workbench::locale::say;

pub(in crate::workbench) const STAGED: usize = 0;
pub(in crate::workbench) const CHANGES: usize = 1;
pub(in crate::workbench) const MERGE: usize = 2;
pub(in crate::workbench) const UNTRACKED: usize = 3;

/// As they stand below each other.
pub(super) const ORDER: [usize; 4] = [MERGE, STAGED, CHANGES, UNTRACKED];

pub(super) fn title(group: usize) -> &'static str {
    match group {
        STAGED => "Staged Changes",
        MERGE => "Merge Changes",
        UNTRACKED => "Untracked Changes",
        _ => say("Changes"),
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Untracked {
    #[default]
    Mixed,
    Separate,
    Hidden,
}

impl Change {
    pub fn is_untracked(&self) -> bool {
        self.status == "U" && !self.staged && !self.conflict
    }
}

/// Nothing if the change does not show at all.
pub(super) fn group(change: &Change, untracked: Untracked) -> Option<usize> {
    if change.conflict {
        Some(MERGE)
    } else if change.staged {
        Some(STAGED)
    } else if !change.is_untracked() {
        Some(CHANGES)
    } else {
        match untracked {
            Untracked::Mixed => Some(CHANGES),
            Untracked::Separate => Some(UNTRACKED),
            Untracked::Hidden => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Badge {
    All,
    Tracked,
    Off,
}

/// Which changes of a folder count for the number on the icon.
#[derive(Clone, Copy)]
pub(super) struct Counting(Untracked, Badge);

impl Counting {
    pub fn count(self, changes: &[Change]) -> u64 {
        let counts = |change: &&Change| match self.1 {
            Badge::Off => false,
            Badge::Tracked => !change.is_untracked(),
            Badge::All => group(change, self.0).is_some(),
        };
        changes.iter().filter(counts).count() as u64
    }
}

impl Workbench {
    pub(super) fn untracked(&self) -> Untracked {
        self.untracked_in(self.git_root())
    }

    pub(super) fn untracked_in(&self, root: &Path) -> Untracked {
        match self.git_setting_in(root, "untrackedChanges").as_str() {
            Some("separate") => Untracked::Separate,
            Some("hidden") => Untracked::Hidden,
            _ => Untracked::Mixed,
        }
    }

    /// Tells the group of each change that has a row of its own.
    pub(super) fn grouping(&self) -> impl Fn(&Change) -> Option<usize> + '_ {
        let untracked = self.untracked();
        // A rename shows once, although it changes two files.
        move |change| group(change, untracked).filter(|_| self.git.visible_change(change))
    }

    /// Whether the list shows a group without changes.
    pub(super) fn shows_empty(&self, group: usize) -> bool {
        group == STAGED && self.git_setting_on("alwaysShowStagedChangesResourceGroup")
    }

    /// Whether there is anything to list.
    pub(in crate::workbench) fn lists_changes(&self) -> bool {
        let grouping = self.grouping();
        let found = self
            .git
            .changes
            .iter()
            .any(|change| grouping(change).is_some());
        found || !self.git.branch.is_empty() && self.shows_empty(STAGED)
    }

    pub(super) fn counting(&self, root: &Path) -> Counting {
        let badge = match self.git_setting_in(root, "countBadge").as_str() {
            Some("off") => Badge::Off,
            Some("tracked") => Badge::Tracked,
            _ => Badge::All,
        };
        Counting(self.untracked_in(root), badge)
    }

    /// What counts in the folder that is shown.
    pub(super) fn own_count(&self) -> u64 {
        self.counting(self.git_root()).count(&self.git.changes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use repository::fixture::run;

    #[test]
    fn untracked_files_go_where_the_setting_says() {
        let dir = tempfile::tempdir().unwrap();
        let root = crate::workspace::canonicalize(dir.path()).unwrap();
        run(&root, &["init", "--template=", "-b", "main"]);
        std::fs::write(root.join("a"), "one").unwrap();
        run(&root, &["add", "a"]);
        std::fs::write(root.join("a"), "two").unwrap();
        std::fs::write(root.join("b"), "one").unwrap();
        let changes = Repository::load(&root).changes;
        let groups = |untracked| {
            let groups = changes.iter().map(|change| group(change, untracked));
            groups.collect::<Vec<_>>()
        };
        use Untracked::*;
        assert_eq!(groups(Mixed), [Some(STAGED), Some(CHANGES), Some(CHANGES)]);
        assert_eq!(
            groups(Separate),
            [Some(STAGED), Some(CHANGES), Some(UNTRACKED)]
        );
        assert_eq!(groups(Hidden), [Some(STAGED), Some(CHANGES), None]);
        let counts = |untracked| {
            [Badge::All, Badge::Tracked, Badge::Off]
                .map(|badge| Counting(untracked, badge).count(&changes))
        };
        assert_eq!(counts(Mixed), [3, 2, 0]);
        assert_eq!(counts(Separate), [3, 2, 0]);
        assert_eq!(counts(Hidden), [2, 2, 0]);
    }
}
