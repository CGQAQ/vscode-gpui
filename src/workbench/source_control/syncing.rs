//! What to do when nothing waits for a commit, and fetching from time to time.
use super::*;
use repository::tool::{Reason, Tool};
use std::{collections::BTreeSet, time::Instant};

/// A picture and its name for themes that have an own one.
type Sign = (&'static str, char);
const BRANCH: Sign = ("git-branch", '\u{ec6f}');
const CHANGED: Sign = ("git-branch-changes", '\u{ec6c}');
const STAGED: Sign = ("git-branch-staged-changes", '\u{ec6d}');
const CONFLICTS: Sign = ("git-branch-conflicts", '\u{ec6e}');
const COMMIT: Sign = ("git-commit", '\u{eafc}');
const LOCK: Sign = ("lock", '\u{ea75}');
pub(super) const SYNC: Sign = ("sync", '\u{ea77}');
const UPLOAD: Sign = ("cloud-upload", '\u{eac3}');

/// What the button below the message is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::workbench) enum Next {
    Commit,
    Publish,
    Sync,
}

/// What a branch needs, and which buttons the setting allows.
#[derive(Clone, Copy, Debug)]
struct Needs {
    commit: bool,
    publish: bool,
    sync: bool,
}

fn next(needs: Needs, shown: &Value) -> Option<Next> {
    let shows = |name: &str| shown[name] != false;
    let commit = shows("commit").then_some(Next::Commit);
    let publish = (needs.publish && shows("publish")).then_some(Next::Publish);
    let sync = (needs.sync && shows("sync")).then_some(Next::Sync);
    let first = commit.filter(|_| needs.commit);
    first.or(publish).or(sync).or(commit)
}

/// What stands beside the branch in the status bar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::workbench) struct SyncItem {
    pub sign: Sign,
    pub text: String,
    pub tip: String,
    /// Nothing while no branch is checked out.
    pub command: Option<&'static str>,
    /// Whether the picture turns.
    pub spins: bool,
}

#[derive(Default)]
pub(in crate::workbench) struct Fetching {
    /// When each repository was fetched the last time.
    last: BTreeMap<PathBuf, Instant>,
    /// These need a login. They wait until the setting was off.
    refused: BTreeSet<PathBuf>,
    task: Option<Task<()>>,
}

impl Fetching {
    fn is_due(&self, root: &Path, period: Duration, now: Instant) -> bool {
        let last = self.last.get(root);
        !self.refused.contains(root)
            && last.is_none_or(|last| now.saturating_duration_since(*last) >= period)
    }
}

impl Workbench {
    pub(in crate::workbench) fn next_step(&self) -> Option<Next> {
        let on_branch = self.git.own_branch().is_some() && !self.git.progress.waits();
        let tracking = &self.git.tracking;
        let needs = Needs {
            commit: self.has_changes_to_commit() || self.git.progress.waits(),
            publish: on_branch && tracking.upstream.is_none(),
            sync: on_branch && tracking.differs(),
        };
        next(needs, self.git_setting("showActionButton"))
    }

    /// The branch with a sign for each kind of change, and what it looks like.
    pub(in crate::workbench) fn branch_item(&self) -> (Sign, String) {
        self.branch_item_of(self.git_root(), &self.git)
    }

    fn branch_item_of(&self, root: &Path, git: &Repository) -> (Sign, String) {
        let state = commits::State::new(&git.changes, self.untracked_in(root), &git.progress);
        let waits = git.progress.waits();
        let own = git.own_branch();
        let mut label = match own {
            Some(branch) => branch.to_owned(),
            None => git.head().chars().take(8).collect(),
        };
        for (is, sign) in [(state.changed, '*'), (state.staged, '+'), (waits, '!')] {
            if is {
                label.push(sign);
            }
        }
        if git.progress.rebasing.is_some() {
            label += " (Rebasing)";
        }
        let remote = git.tracking.upstream().map(|(remote, _)| remote);
        let sign = match own {
            None => COMMIT,
            Some(branch) if self.protects_branch_in(root, branch, remote) => LOCK,
            _ if waits => CONFLICTS,
            _ if state.staged => STAGED,
            _ if state.changed => CHANGED,
            _ => BRANCH,
        };
        (sign, label)
    }

    pub(in crate::workbench) fn sync_item(&self) -> Option<SyncItem> {
        let item = self.sync_item_of(self.git_root(), &self.git)?;
        Some(self.busy_item(item))
    }

    fn sync_item_of(&self, root: &Path, git: &Repository) -> Option<SyncItem> {
        let tracking = &git.tracking;
        let is_on = *self.git_setting_in(root, "enableStatusBarSync") != false;
        if tracking.remotes.is_empty() || !is_on {
            return None;
        }
        let on_branch = git.own_branch().is_some() && git.has_commits();
        let (sign, tip, command) = if !on_branch {
            (SYNC, String::new(), None)
        } else if tracking.upstream.is_some() {
            (SYNC, tracking.tip(), Some("git.sync"))
        } else {
            (UPLOAD, "Publish Branch".into(), Some("git.publish"))
        };
        Some(SyncItem {
            sign,
            text: if on_branch {
                tracking.counts()
            } else {
                String::new()
            },
            tip,
            command: command.filter(|_| self.git_update.is_none()),
            spins: false,
        })
    }

    /// The branch of a repository, and how far it is from its remote.
    pub(in crate::workbench) fn repository_items(
        &self,
        known: &repositories::Known,
    ) -> Option<((Sign, String), Option<SyncItem>)> {
        let git = self.state_of(known);
        let root = &known.place.root;
        (!git.branch.is_empty())
            .then(|| (self.branch_item_of(root, git), self.sync_item_of(root, git)))
    }

    /// The same in words.
    pub(super) fn repository_labels(&self, known: &repositories::Known) -> String {
        let Some(((_, branch), sync)) = self.repository_items(known) else {
            return String::new();
        };
        let sync = sync.map(|sync| sync.text).unwrap_or_default();
        format!("{branch} {sync}").trim_end().to_owned()
    }

    /// Fetch what is due, unless Git is busy or somebody works elsewhere.
    pub(super) fn fetch_sometimes(&mut self, cx: &mut Context<Self>) {
        let active = cx.active_window().is_some() || cfg!(feature = "smoke");
        if self.git_fetching.task.is_some()
            || self.git_update.is_some()
            || self.git_commit.running
            || !self.trust.trusted
            || !active
            || self.is_metered()
        {
            return;
        }
        let now = Instant::now();
        let mut roots = self.known_roots();
        roots.retain(|root| {
            let setting = self.git_setting_in(root, "autofetch");
            let on = *setting == true || setting == "all";
            if !on {
                self.git_fetching.refused.remove(root);
            }
            let period = self.git_setting_in(root, "autofetchPeriod").as_f64();
            let period = Duration::from_secs_f64(period.unwrap_or(180.).clamp(1., 1e6));
            on && self.git_fetching.is_due(root, period, now)
        });
        if roots.is_empty() || !self.require_trust(cx) {
            return;
        }
        let jobs: Vec<_> = (roots.into_iter())
            .map(|root| {
                let all = self.git_setting_in(&root, "autofetch") == "all";
                let prune = *self.git_setting_in(&root, "pruneOnFetch") == true;
                (root, all, prune)
            })
            .collect();
        let work = cx.background_spawn(async move {
            let fetch = |(root, all, prune): (PathBuf, bool, bool)| {
                let git = Tool::new(&root);
                let done = git.and_then(|git| match all {
                    _ if git.remotes()?.is_empty() => Ok(()),
                    true => git.fetch_all(prune),
                    false => git.fetch(None, None, prune),
                });
                (root, done)
            };
            jobs.into_iter().map(fetch).collect::<Vec<_>>()
        });
        self.git_fetching.task = Some(cx.spawn(async move |this, cx| {
            let done = work.await;
            let _ = this.update(cx, |app, cx| {
                app.git_fetching.task = None;
                for (root, done) in done {
                    match done {
                        Err(error) if error.reason == Reason::Authentication => {
                            app.log(format!("[git] {}", error.text()));
                            app.git_fetching.refused.insert(root.clone());
                        }
                        Err(error) => app.log(format!("[git] {}", error.text())),
                        Ok(()) => {}
                    }
                    app.git_fetching.last.insert(root, Instant::now());
                }
                app.read_git(cx);
            });
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_commit_comes_before_the_remote() {
        let needs = |commit, publish, sync| Needs {
            commit,
            publish,
            sync,
        };
        let all = json!({"commit": true, "publish": true, "sync": true});
        assert_eq!(next(needs(true, true, false), &all), Some(Next::Commit));
        assert_eq!(next(needs(false, true, false), &all), Some(Next::Publish));
        assert_eq!(next(needs(false, false, true), &all), Some(Next::Sync));
        assert_eq!(next(needs(false, false, false), &all), Some(Next::Commit));
        let some = json!({"commit": false, "sync": false});
        assert_eq!(next(needs(true, true, false), &some), Some(Next::Publish));
        assert_eq!(next(needs(true, false, true), &some), None);
        assert_eq!(
            next(needs(false, true, false), &Value::Null),
            Some(Next::Publish)
        );
    }

    #[test]
    fn a_repository_is_fetched_again_after_the_period() {
        let start = Instant::now();
        let root = Path::new("/a");
        let period = Duration::from_secs(60);
        let mut state = Fetching::default();
        assert!(state.is_due(root, period, start));
        state.last.insert(root.into(), start);
        assert!(!state.is_due(root, period, start + Duration::from_secs(59)));
        assert!(state.is_due(root, period, start + period));
        state.refused.insert(root.into());
        assert!(!state.is_due(root, period, start + period));
    }
}
