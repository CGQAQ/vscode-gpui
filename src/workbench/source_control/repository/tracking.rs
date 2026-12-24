//! Where the current branch stands next to the one on the remote.
use super::*;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(in crate::workbench) struct Tracking {
    pub remotes: Vec<remotes::Remote>,
    /// The branch that the current one follows, such as `origin/main`.
    pub upstream: Option<String>,
    /// Commits that only the remote has.
    pub behind: usize,
    /// Commits that only this branch has.
    pub ahead: usize,
}

impl Tracking {
    /// Read a line above the files in the status of Git.
    pub(super) fn read(&mut self, line: &[u8]) {
        let line = String::from_utf8_lossy(line);
        if let Some(name) = line.strip_prefix("# branch.upstream ") {
            self.upstream = Some(name.to_owned());
        } else if let Some(counts) = line.strip_prefix("# branch.ab ") {
            let count = |sign| {
                let mut counts = counts.split(' ');
                let count = counts.find_map(|count| count.strip_prefix(sign));
                count.and_then(|count| count.parse().ok()).unwrap_or(0)
            };
            (self.ahead, self.behind) = (count('+'), count('-'));
        }
    }

    /// The remote and its branch. A name of a remote can have a slash too.
    pub fn upstream(&self) -> Option<(&str, &str)> {
        let full = self.upstream.as_deref()?;
        let known = self.remotes.iter().find_map(|remote| {
            let rest = full.strip_prefix(&remote.name)?;
            Some((remote.name.as_str(), rest.strip_prefix('/')?))
        });
        known.or_else(|| full.split_once('/'))
    }

    pub fn differs(&self) -> bool {
        self.upstream.is_some() && self.behind + self.ahead > 0
    }

    /// Both numbers, or nothing if there is nothing to do.
    pub fn counts(&self) -> String {
        if self.differs() {
            format!("{}↓ {}↑", self.behind, self.ahead)
        } else {
            String::new()
        }
    }

    pub fn button_title(&self) -> String {
        let count = |count, arrow| match count {
            0 => String::new(),
            _ => format!(" {count}{arrow}"),
        };
        let (behind, ahead) = (count(self.behind, '↓'), count(self.ahead, '↑'));
        format!("Sync Changes{behind}{ahead}")
    }

    pub fn tip(&self) -> String {
        let Some(upstream) = self.upstream.as_ref().filter(|_| self.differs()) else {
            return "Synchronize Changes".into();
        };
        let Self { behind, ahead, .. } = self;
        match (behind, ahead) {
            (_, 0) => format!("Pull {behind} commits from {upstream}"),
            (0, _) => format!("Push {ahead} commits to {upstream}"),
            _ => format!("Pull {behind} and push {ahead} commits between {upstream}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fixture::{run, seed, write};

    #[test]
    fn numbers_come_with_what_they_mean() {
        let mut state = Tracking::default();
        assert_eq!(state.tip(), "Synchronize Changes");
        state.read(b"# branch.ab +2 -13");
        assert!(!state.differs());
        state.read(b"# branch.upstream origin/fix/a");
        assert_eq!((state.ahead, state.behind), (2, 13));
        assert_eq!(state.counts(), "13↓ 2↑");
        assert_eq!(
            state.tip(),
            "Pull 13 and push 2 commits between origin/fix/a"
        );
        assert_eq!(state.button_title(), "Sync Changes 13↓ 2↑");
        state.read(b"# branch.ab +0 -1");
        assert_eq!(state.button_title(), "Sync Changes 1↓");
        assert_eq!(state.tip(), "Pull 1 commits from origin/fix/a");
        state.read(b"# branch.ab +4 -0");
        assert_eq!(state.tip(), "Push 4 commits to origin/fix/a");
        state.read(b"# branch.ab +0 -0");
        assert_eq!((state.counts().as_str(), state.differs()), ("", false));
    }

    #[test]
    fn a_repository_knows_how_far_its_remote_is() {
        let dir = tempfile::tempdir().unwrap();
        let base = crate::workspace::canonicalize(dir.path()).unwrap();
        let (root, other, _) = seed(&base);
        write(&other, "theirs");
        run(&other, &["push", "origin", "main"]);
        write(&root, "ours");
        run(&root, &["fetch"]);
        let state = Repository::load(&root).tracking;
        assert_eq!(state.upstream.as_deref(), Some("origin/main"));
        assert_eq!((state.behind, state.ahead), (1, 1));
        assert_eq!(state.upstream(), Some(("origin", "main")));
        let shown = Repository::extension_snapshot(&root, Reading::default()).unwrap();
        assert_eq!(
            shown["upstream"],
            serde_json::json!({"remote": "origin", "name": "main"})
        );
        assert_eq!((&shown["ahead"], &shown["behind"]), (&1.into(), &1.into()));
        assert_eq!(shown["remotes"][0]["name"], "origin");
        run(&root, &["switch", "-c", "new"]);
        let state = Repository::load(&root).tracking;
        assert_eq!((state.remotes.len(), state.upstream), (1, None));
        run(&root, &["remote", "remove", "origin"]);
        assert_eq!(Repository::load(&root).tracking, Tracking::default());
    }
}
