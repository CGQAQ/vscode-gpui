//! Git of a folder on another computer. It runs next to the folder, and this
//! window shows what it says and asks its questions. See `remote/git.rs`.
use super::*;
use crate::remote::{
    self,
    git::{News, Ready, Runner},
};
use distant::Reach;
use helper::Desk;
use link::{Change, Watched};
use remote::link;
use std::{sync::Arc, time::Instant};

/// How often to ask a computer that can't watch its files.
const PAUSE: Duration = Duration::from_secs(30);

/// What the other computer has said about changes since the last look.
#[derive(Default)]
pub(in crate::workbench) struct Changes {
    seen: bool,
    /// Another commit or index. The author of a line can be another one, too.
    commits: bool,
    /// It can't watch its files.
    pub blind: bool,
    asked: Option<Instant>,
}

impl Changes {
    /// A path of the other computer has changed.
    fn hear(&mut self, path: &str) {
        let own = path.split_once("/.git/").map(|(_, own)| own);
        // Git makes these for a moment, and nobody else sees them.
        if own.is_some_and(|own| own.ends_with(".lock") || own.starts_with("objects/")) {
            return;
        }
        self.seen = true;
        self.commits |=
            own.is_some_and(|own| matches!(own.rsplit('/').next(), Some("HEAD" | "index")));
    }

    fn is_due(&self) -> bool {
        self.seen || self.blind && self.asked.is_none_or(|time| time.elapsed() > PAUSE)
    }
}

/// Why Git doesn't run over there now.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Trouble {
    /// It can still come.
    Waiting,
    /// There is none.
    Missing,
    Failed(String),
}

impl Trouble {
    fn text(&self, place: &str) -> String {
        match self {
            Self::Waiting => format!("Waiting for Git on {place}..."),
            Self::Missing => format!(
                "Git was not found on {place}. Install it there, or set \"git.path\" in the settings of that computer."
            ),
            Self::Failed(why) if why.is_empty() => {
                format!("Git can't run on {place}, because its server has another version.")
            }
            Self::Failed(why) => why.clone(),
        }
    }
}

fn trouble(reach: Reach, ready: Option<&Ready>, problem: Option<String>) -> Option<Trouble> {
    match (reach, ready, problem) {
        (Reach::Here, Some(Ready { git: Some(_), .. }), _) => None,
        (Reach::Here, Some(_), _) => Some(Trouble::Missing),
        (Reach::Here, None, Some(why)) => Some(Trouble::Failed(why)),
        _ => Some(Trouble::Waiting),
    }
}

impl Workbench {
    fn git_there(&self) -> Option<&Arc<Runner>> {
        self.host.as_ref()?.git.as_ref()
    }

    fn git_trouble(&self) -> Option<Trouble> {
        self.authority()?;
        let runner = self.git_there();
        let ready = runner.and_then(|runner| runner.ready());
        let problem = runner.and_then(|runner| runner.problem());
        trouble(self.distant.reach(), ready.as_ref(), problem)
    }

    /// Whether Git can run for the folder of this window, on the computer
    /// that has it.
    pub(in crate::workbench) fn git_may_run(&self) -> bool {
        match self.authority() {
            Some(_) => self.distant.trusted && self.git_trouble().is_none(),
            None => self.trust.trusted,
        }
    }

    /// Whether it is too early to say that something is missing.
    pub(in crate::workbench) fn git_is_awaited(&self) -> bool {
        self.git_trouble() == Some(Trouble::Waiting)
    }

    /// The same as `git_may_run`, but the user learns why not.
    pub(in crate::workbench) fn require_git(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.require_trust_there(cx) {
            return false;
        }
        let note = self.git_note();
        if let Some(text) = note.clone() {
            self.message("info", text, cx);
        }
        note.is_none()
    }

    /// What Source Control says as long as Git doesn't run over there.
    pub(in crate::workbench) fn git_note(&self) -> Option<String> {
        let place = remote::place(self.authority()?);
        Some(self.git_trouble()?.text(&place))
    }

    pub(in crate::workbench) fn hear_git_there(
        &mut self,
        news: News,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match news {
            News::Ready => {
                let Some(runner) = self.git_there().cloned() else {
                    return;
                };
                if let Some(git) = runner.ready().and_then(|ready| ready.git) {
                    let place = remote::place(&runner.authority);
                    self.log(format!("Git {} runs on {place}: {}", git.version, git.path));
                }
                let desk = Desk::there(runner.questions.clone());
                self.serve_git(desk, w, cx);
                self.ask_git_again(cx);
            }
            News::Gone(why) if !why.is_empty() => self.log(why),
            News::Gone(_) => {}
        }
        cx.notify();
    }

    /// Nobody has seen what happened over there meanwhile.
    pub(in crate::workbench) fn ask_git_again(&mut self, cx: &mut Context<Self>) {
        if self.authority().is_some() && self.git_may_run() {
            self.git_task = None;
            self.look_again(cx);
            self.sync_timeline(cx);
            self.refresh_timeline(false, cx);
            self.refresh_git_gutters(cx);
            self.sync_blame(true, cx);
        }
    }

    pub(in crate::workbench) fn hear_changes_there(&mut self, changes: &[(Change, String)]) {
        for (_, path) in changes {
            self.distant.git.hear(path);
        }
    }

    /// Read the state again after the other computer has said that something
    /// is different.
    pub(in crate::workbench) fn follow_git_there(&mut self, cx: &mut Context<Self>) {
        let is_busy = self.git_is_writing() || self.git_task.is_some();
        if is_busy || !self.distant.git.is_due() || !self.git_may_run() {
            return;
        }
        let others = self.other_followed();
        if !self.git_is_followed() && others.is_empty() {
            return;
        }
        let state = &mut self.distant.git;
        state.seen = false;
        state.asked = Some(Instant::now());
        if std::mem::take(&mut state.commits) || state.blind {
            self.sync_blame(true, cx);
        }
        self.refresh_git(cx);
        if !others.is_empty() {
            cx.spawn(async move |this, cx| Self::read_others(&this, others, cx).await)
                .detach();
        }
    }

    /// What Git needs to know from outside of the folders of the window: the
    /// rest of a repository around one of them, and where a worktree or a
    /// submodule has its data.
    pub(in crate::workbench) fn watched_for_git(&self) -> Vec<Watched> {
        let project = &self.workspace.project;
        let is_outside = |path: &Path| project.folder(path).is_none();
        let mut all: Vec<Watched> = vec![];
        let mut add = |path: PathBuf, excludes: Vec<String>| {
            let Some(path) = remote::there(&path) else {
                return;
            };
            if !all.iter().any(|one| one.path == path) {
                all.push(Watched {
                    path,
                    recursive: true,
                    excludes,
                });
            }
        };
        for known in &self.repositories.all {
            let root = &known.place.root;
            if is_outside(root) {
                let rules = self.settings.merged(Some(root), "files.watcherExclude");
                let on = rules.into_iter().filter(|(_, on)| *on == true);
                add(root.clone(), on.map(|(rule, _)| rule).collect());
            }
            if let Some(main) = known.place.parent.as_ref().filter(|main| is_outside(main)) {
                add(main.join(".git"), vec!["**/objects/**".into()]);
            }
        }
        all
    }

    /// The window has no trust in the folder any more.
    pub(in crate::workbench) fn leave_git_there(&mut self) {
        self.git_task = None;
        self.git_diff = None;
        self.git_merges.retain(|_, merge| merge.is_local());
        self.git = Default::default();
    }
}

/// Whether a file exists on the computer that has it. This can take a while.
pub(in crate::workbench) fn is_there(path: &Path) -> std::io::Result<bool> {
    match remote::is(path) {
        true => ground::files::try_exists(path),
        // Without a permission to look, there is nothing to compare either.
        false => Ok(path.exists()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::remote::git::Program;

    #[test]
    fn only_some_changes_matter_for_git() {
        let heard = |path: &str| {
            let mut changes = Changes::default();
            changes.hear(path);
            (changes.is_due(), changes.commits)
        };
        assert_eq!(heard("/work/src/main.rs"), (true, false));
        assert_eq!(heard("/work/HEAD"), (true, false));
        assert_eq!(heard("/work/.git/HEAD"), (true, true));
        assert_eq!(heard("/work/.git/worktrees/tree/index"), (true, true));
        assert_eq!(heard("/work/.git/refs/heads/main"), (true, false));
        assert_eq!(heard("/work/.git/index.lock"), (false, false));
        assert_eq!(heard("/work/.git/objects/ab/cdef"), (false, false));
        // Without news, only a computer that can't tell them is asked.
        let mut changes = Changes::default();
        assert!(!changes.is_due());
        changes.blind = true;
        assert!(changes.is_due());
        changes.asked = Some(Instant::now());
        assert!(!changes.is_due());
    }

    #[test]
    fn what_is_missing_has_a_reason() {
        let ready = |git: bool| Ready {
            system: "linux".into(),
            home: "/home/me".into(),
            git: git.then(|| Program {
                path: "git".into(),
                version: "2.43.0".into(),
            }),
            clones: None,
        };
        let (some, none) = (ready(true), ready(false));
        assert_eq!(trouble(Reach::Here, Some(&some), None), None);
        assert_eq!(
            trouble(Reach::Here, Some(&none), None),
            Some(Trouble::Missing)
        );
        // Without a connection nothing runs, and it can come back.
        for reach in [Reach::Opening, Reach::Again, Reach::Lost] {
            assert_eq!(
                trouble(reach, Some(&some), Some("It ended.".into())),
                Some(Trouble::Waiting)
            );
        }
        assert_eq!(trouble(Reach::Here, None, None), Some(Trouble::Waiting));
        let old = trouble(Reach::Here, None, Some(String::new())).unwrap();
        assert!(old.text("box").contains("another version"));
        assert!(Trouble::Missing.text("box").contains("git.path"));
    }
}
