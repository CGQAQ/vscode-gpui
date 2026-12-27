//! The commands that commit, and the questions before and the work after it.
use super::*;
use flow::{Flow, Step, Stop};
use groups::{CHANGES, MERGE, STAGED, Untracked};
use repository::{progress::Progress, tool::CommitOptions};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

pub(in crate::workbench) const COMMIT: &str = "git.commit";
/// What the menu beside the button offers.
pub(in crate::workbench) const ONLY: &str = "codeGPUI.git.commitOnly";
pub(in crate::workbench) const AND_PUSH: &str = "codeGPUI.git.commitAndPush";
pub(in crate::workbench) const AND_SYNC: &str = "codeGPUI.git.commitAndSync";

const UNDO: &str = "git.undoCommit";
const TEMPLATE: &str = "git.restoreCommitTemplate";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::workbench) enum After {
    Nothing,
    Push,
    Sync,
}

/// What a command asks for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Wish {
    all: bool,
    amend: bool,
    empty: bool,
    no_verify: bool,
    sign_off: bool,
    /// Nothing leaves it to the settings.
    after: Option<After>,
}

fn parse(id: &str) -> Option<Wish> {
    let after = |after| Wish {
        after: Some(after),
        ..Default::default()
    };
    match id {
        ONLY => return Some(after(After::Nothing)),
        AND_PUSH => return Some(after(After::Push)),
        AND_SYNC => return Some(after(After::Sync)),
        _ => {}
    }
    let mut rest = id.strip_prefix(COMMIT)?;
    let mut has = |word| match rest.strip_prefix(word) {
        Some(next) => {
            rest = next;
            true
        }
        None => false,
    };
    // What is staged is all that a commit has anyway.
    let _ = has("Staged");
    let wish = Wish {
        all: has("All"),
        empty: has("Empty"),
        sign_off: has("Signed"),
        amend: has("Amend"),
        no_verify: has("NoVerify"),
        after: None,
    };
    rest.is_empty().then_some(wish)
}

pub(in crate::workbench) fn handles(id: &str) -> bool {
    parse(id).is_some() || matches!(id, UNDO | TEMPLATE)
}

/// What there is to commit.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct State {
    pub staged: bool,
    pub changed: bool,
    /// Whether some of what has changed is not just a new file.
    tracked: bool,
    conflicts: bool,
    merging: bool,
    rebasing: bool,
}

impl State {
    pub(super) fn new(changes: &[Change], untracked: Untracked, progress: &Progress) -> Self {
        let of = |group| {
            let mut changes = changes.iter();
            changes.any(|change| groups::group(change, untracked) == Some(group))
        };
        let tracked = |change: &Change| {
            !change.is_untracked() && groups::group(change, untracked) == Some(CHANGES)
        };
        Self {
            staged: of(STAGED),
            changed: of(CHANGES),
            tracked: changes.iter().any(tracked),
            conflicts: of(MERGE),
            merging: progress.merging,
            rebasing: progress.rebasing.is_some(),
        }
    }

    /// A merge without conflicts can end even if it changes nothing.
    fn merge_is_ready(self) -> bool {
        self.merging && !self.conflicts
    }

    /// Nothing is staged, but there is something that could be.
    fn asks_for_all(self, wish: Wish) -> bool {
        let goes_on = (self.merging || self.rebasing) && !self.tracked;
        let nothing_staged = self.changed && !self.staged;
        nothing_staged && !wish.all && !wish.amend && !goes_on && !self.merge_is_ready()
    }

    fn has_nothing(self, wish: Wish, only_tracked: bool) -> bool {
        !self.staged
            && (!self.changed || !wish.all || only_tracked && !self.tracked)
            && !(wish.amend || wish.empty || self.merging || self.rebasing)
    }
}

/// How severe a problem is. Errors come first.
fn severity(level: &str) -> usize {
    ["error", "warn", "info", "hint"]
        .iter()
        .position(|other| level.starts_with(other))
        .unwrap_or(3)
}

/// Whether a problem should be solved before a commit.
fn counts(problem: &host::Problem, sources: &BTreeMap<String, String>) -> bool {
    let Some(source) = &problem.source else {
        return false;
    };
    let reaches = |name: &str| {
        let level = sources.get(name).filter(|level| *level != "none");
        level.is_some_and(|level| severity(&problem.severity) <= severity(level))
    };
    let ignored = sources.get(source).is_some_and(|level| level == "none");
    !ignored && (reaches(source) || reaches("*"))
}

/// What comes after the question about files that are not saved.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Unsaved {
    Commit,
    Stash,
}

impl Unsaved {
    fn setting(self) -> &'static str {
        match self {
            Self::Commit => "promptToSaveFilesBeforeCommit",
            Self::Stash => "promptToSaveFilesBeforeStash",
        }
    }

    fn buttons(self) -> [&'static str; 2] {
        match self {
            Self::Commit => ["Save All & Commit Changes", "Commit Changes"],
            Self::Stash => ["Save All & Stash", "Stash Anyway"],
        }
    }

    fn question(self, names: &[String]) -> String {
        let (what, before) = match self {
            Self::Commit => ("commit", "committing"),
            Self::Stash => ("stash", "stashing"),
        };
        match names {
            [one] => format!(
                "The following file has unsaved changes which won't be included in the {what} if you proceed: {one}.\n\nWould you like to save it before {before}?"
            ),
            _ => format!(
                "There are {} unsaved files.\n\nWould you like to save them before {before}?",
                names.len()
            ),
        }
    }
}

fn problems_question(names: &[String]) -> String {
    let how = "How would you like to proceed?";
    match names {
        [one] => {
            format!("The following file has unresolved diagnostics: '{one}'.\n\n{how}")
        }
        _ => format!(
            "There are {} files that have unresolved diagnostics.\n\n{how}",
            names.len()
        ),
    }
}

impl Flow {
    fn message(&mut self) -> Step<String> {
        self.app(|app, _, cx| app.git_commit.input.read(cx).value().to_string())
    }

    fn state(&mut self) -> Step<(State, Vec<Change>)> {
        self.app(|app, _, _| {
            let changes = app.git.changes.clone();
            let state = State::new(&changes, app.untracked(), &app.git.progress);
            (state, changes)
        })
    }

    /// Offer to save files, so that Git gets what the editors show.
    pub(super) async fn save_first(&mut self, changes: &[Change], before: Unsaved) -> Step {
        let staged: Vec<_> = (changes.iter())
            .filter(|change| change.staged)
            .map(|change| change.path.clone())
            .collect();
        let found = self.app(|app, _, _| {
            if app.git_setting_is(before.setting(), "never") {
                return BTreeSet::new();
            }
            let only_staged = !staged.is_empty() || app.git_setting_is(before.setting(), "staged");
            let dirty = app.tabs.iter().filter(|tab| tab.dirty());
            dirty
                .filter_map(Tab::file)
                .filter(|path| path.starts_with(app.git_root()))
                .filter(|path| !only_staged || staged.iter().any(|other| other == path))
                .map(Path::to_owned)
                .collect()
        })?;
        if found.is_empty() {
            return Ok(());
        }
        let names: Vec<_> = found.iter().map(|path| name(path)).collect();
        let question = before.question(&names);
        if self.ask(&question, &before.buttons()).await? == 1 {
            return Ok(());
        }
        self.save(&found).await?;
        if before == Unsaved::Stash {
            return Ok(());
        }
        let again: Vec<_> = found.into_iter().filter(|p| staged.contains(p)).collect();
        self.git(move |git| git.add(&again, false)).await?;
        self.reload().await
    }

    pub(super) async fn save(&mut self, paths: &BTreeSet<PathBuf>) -> Step {
        for path in paths {
            let ready = self.app(|app, w, cx| {
                // The first editor of a notebook writes for all of them.
                let is_twin = |tab: &Tab| matches!(tab, Tab::Twin(_));
                let is_it = |tab: &Tab| tab.file() == Some(path) && tab.dirty() && !is_twin(tab);
                let ix = app.tabs.iter().position(is_it)?;
                Some(app.save_and_tell(ix, saving::Reason::Manual, w, cx))
            })?;
            if let Some(ready) = ready {
                // It closes, whether the file could be saved or not.
                let _ = ready.recv().await;
            }
        }
        let is_left = |app: &mut Workbench| {
            let mut tabs = app.tabs.iter().filter(|tab| tab.dirty());
            tabs.any(|tab| tab.file().is_some_and(|path| paths.contains(path)))
        };
        // Notebooks and other editors do not tell when they are done.
        for _ in 0..100 {
            if !self.app(|app, _, _| is_left(app))? {
                return Ok(());
            }
            let pause = Duration::from_millis(50);
            self.pause(pause).await;
        }
        Err(Stop::Quiet)
    }

    async fn check_problems(&mut self, changes: &[Change], state: State, tracked: bool) -> Step {
        if !self.is_on("diagnosticsCommitHook.enabled")? {
            return Ok(());
        }
        let is_in = |change: &&Change| {
            if state.staged {
                change.staged
            } else {
                !change.conflict && !(tracked && change.is_untracked())
            }
        };
        let paths: BTreeSet<_> = (changes.iter().filter(is_in))
            .map(|change| change.path.clone())
            .collect();
        let names: Vec<_> = self.app(|app, _, _| {
            let sources = app.problem_sources();
            let problems: Vec<_> = (app.problems.iter())
                .chain(&app.quiet_problems)
                .filter(|problem| counts(problem, &sources))
                .map(|problem| &problem.path)
                .collect();
            let found = paths.iter().filter(|path| problems.contains(path));
            found.map(|path| name(path)).collect()
        })?;
        if names.is_empty() {
            return Ok(());
        }
        let buttons = ["Commit Anyway", "View Problems"];
        if self.ask(&problems_question(&names), &buttons).await? == 1 {
            self.app(|app, w, cx| app.command(&Cmd(problems::FOCUS), w, cx))?;
            return Err(Stop::Quiet);
        }
        Ok(())
    }

    /// Files around the open folder are not in the list, and maybe submodules,
    /// but Git commits all that is staged.
    async fn check_hidden(&mut self, changes: &[Change]) -> Step {
        let known: BTreeSet<_> = changes.iter().map(|change| change.path.clone()).collect();
        let staged = self.git(|git| git.staged_paths()).await?;
        let hidden: Vec<_> = staged
            .iter()
            .filter(|path| !known.contains(*path))
            .collect();
        let Some(first) = hidden.first() else {
            return Ok(());
        };
        let text = match hidden.len() {
            1 => format!(
                "'{}' is staged too, but the list does not show it.",
                name(first)
            ),
            count => format!("{count} more files are staged, but the list does not show them."),
        };
        let hides_submodules = self.is_on("ignoreSubmodules")?;
        let kinds = match hides_submodules {
            true => "submodules, or files outside the open folder",
            false => "files outside the open folder",
        };
        let text = format!("{text}\n\nThey can be {kinds}. Would you like to commit them as well?");
        self.ask(&text, &["Commit Anyway"]).await.map(|_| ())
    }

    async fn ask_for_message(&mut self, branch: &str) -> Step<String> {
        let placeholder = if branch.is_empty() {
            "Commit message".into()
        } else {
            format!("Message (commit on \"{branch}\")")
        };
        self.input("Please provide a commit message", placeholder)
            .await
    }

    /// `then` is a command of an extension that follows.
    async fn commit(&mut self, mut wish: Wish, then: Option<String>) -> Step {
        if wish.empty {
            let text = "Are you sure you want to create an empty commit?";
            let buttons = ["Yes", "Yes, Don't Show Again"];
            self.confirm("confirmEmptyCommits", text, buttons).await?;
        }
        let (mut state, mut changes) = self.state()?;
        if !wish.empty {
            self.save_first(&changes, Unsaved::Commit).await?;
            (state, changes) = self.state()?;
            let mut smart = self.is_on("enableSmartCommit")?;
            if !smart && state.asks_for_all(wish) {
                if !self.is_on("suggestSmartCommit")? {
                    return Ok(());
                }
                let text = "There are no staged changes to commit.\n\nWould you like to stage all your changes and commit them directly?";
                let answer = self.ask(text, &["Yes", "Always", "Never"]).await?;
                self.app(|app, _, cx| match answer {
                    1 => app.set_preference(false, "git.enableSmartCommit", json!(true), cx),
                    2 => app.set_preference(false, "git.suggestSmartCommit", json!(false), cx),
                    _ => {}
                })?;
                if answer == 2 {
                    return Ok(());
                }
                smart = true;
            }
            wish.all |= smart && !state.staged && !state.merge_is_ready();
        }

        let (only_tracked, hides_new) = self.app(|app, _, _| {
            let tracked = app.git_setting_is("smartCommitChanges", "tracked");
            (tracked, app.untracked() != Untracked::Mixed)
        })?;
        if state.has_nothing(wish, only_tracked) {
            let text = "There are no changes to commit.";
            self.ask(text, &["Create Empty Commit"]).await?;
            wish.empty = true;
        }
        if wish.no_verify {
            if !self.is_on("allowNoVerifyCommit")? {
                return Err(Stop::Say("error", "Commits without verification are not allowed, please enable them with the \"git.allowNoVerifyCommit\" setting.".into()));
            }
            let text = "You are about to commit your changes without verification, this skips pre-commit hooks and can be undesirable.\n\nAre you sure to continue?";
            let buttons = ["OK", "OK, Don't Ask Again"];
            self.confirm("confirmNoVerifyCommit", text, buttons).await?;
        }
        let mut options = CommitOptions {
            amend: wish.amend,
            empty: wish.empty,
            no_verify: wish.no_verify,
            sign: self.is_on("enableCommitSigning")?,
            sign_off: wish.sign_off || self.is_on("alwaysSignOff")?,
            own_name: self.is_on("requireGitUserConfig")?,
            ..Default::default()
        };

        let mut message = self.message()?;
        if message.is_empty() && self.app(|app, w, cx| app.git_opens_editors(w, cx))? {
            options.editor = true;
            options.verbose = self.is_on("verboseCommit")?;
        } else if message.is_empty() {
            let (branch, has_commits) =
                self.app(|app, _, _| (app.git.branch.clone(), app.git.has_commits()))?;
            if !(wish.amend && has_commits) {
                message = self.ask_for_message(&branch).await?;
                if message.is_empty() {
                    return Ok(());
                }
            }
        }
        let tracked = only_tracked || hides_new;
        self.check_problems(&changes, state, wish.all && tracked)
            .await?;
        self.check_hidden(&changes).await?;
        self.check_branch().await?;

        self.app(|app, _, cx| {
            app.git_commit.running = true;
            cx.notify();
        })?;
        let text = message.clone();
        self.did = (!state.rebasing).then_some("commit");
        self.git(move |git| {
            if wish.all {
                git.add_all(tracked)?;
            }
            if state.rebasing {
                return git.continue_rebase();
            }
            git.commit(
                Some(text.as_str()).filter(|text| !text.is_empty()),
                &options,
            )
        })
        .await?;
        if !state.rebasing {
            self.foresee(|git| git.foresee_commit(wish.all, wish.all && !tracked))?;
        }
        // A rebase can go on to other files.
        self.wrote_files |= state.rebasing;
        self.reload().await?;
        self.app(|app, w, cx| {
            app.git_commit.running = false;
            if !message.is_empty() {
                let template = app.git.progress.template.clone();
                app.fill_commit_message(template, w, cx);
            }
        })?;
        let of = |staged| -> Vec<_> {
            let changes = changes.iter().filter(|change| change.staged == staged);
            changes.map(|change| change.path.clone()).collect()
        };
        let changed = if wish.all && !tracked {
            of(false)
        } else {
            vec![]
        };
        self.close_diffs(&of(true), &changed)?;
        if state.rebasing {
            return Ok(());
        }
        if let Some(command) = then {
            return self.run_after(&command).await;
        }
        match self.app(|app, _, _| app.after_commit(wish.after))? {
            After::Nothing => Ok(()),
            After::Push => self.push().await,
            After::Sync => self.sync().await,
        }
    }

    async fn undo_commit(&mut self) -> Step {
        let Some(last) = self.git(|git| git.last_commit()).await? else {
            return Stop::warn("Can't undo because HEAD doesn't point to any commit.");
        };
        if last.parents > 1 {
            let text = "The last commit was a merge commit. Are you sure you want to undo it?";
            self.ask(text, &["Undo merge commit"]).await?;
        }
        let message = last.message.clone();
        self.git(move |git| git.undo_commit(&last)).await?;
        self.app(|app, w, cx| app.fill_commit_message(message, w, cx))
    }
}

impl Workbench {
    pub(in crate::workbench) fn commit_command(
        &mut self,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match (id, parse(id)) {
            (UNDO, _) => self.git_flow(w, cx, async |flow| flow.undo_commit().await),
            (TEMPLATE, _) => {
                let template = self.git.progress.template.clone();
                self.fill_commit_message(template, w, cx);
            }
            (_, Some(wish)) => {
                self.git_flow(w, cx, async move |flow| flow.commit(wish, None).await)
            }
            _ => {}
        }
    }

    pub(in crate::workbench) fn commit_then(
        &mut self,
        then: &api::AfterCommit,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let then = Some(then.command.clone());
        self.git_flow(w, cx, async move |flow| {
            flow.commit(Wish::default(), then).await
        });
    }

    /// What the button of the message does besides the commit.
    pub(in crate::workbench) fn usual_after(&self) -> After {
        let chosen = self.changes.after_commit(self.git_root());
        if let Some(after) = chosen.filter(|_| self.git_setting_on("rememberPostCommitCommand")) {
            after
        } else if self.git_setting_is("postCommitCommand", "push") {
            After::Push
        } else if self.git_setting_is("postCommitCommand", "sync") {
            After::Sync
        } else {
            After::Nothing
        }
    }

    fn after_commit(&mut self, chosen: Option<After>) -> After {
        let Some(after) = chosen else {
            return self.usual_after();
        };
        let root = self.git_root().to_owned();
        let remembers = self.git_setting_on("rememberPostCommitCommand");
        self.changes
            .remember_after(root, remembers.then_some(after));
        after
    }

    /// Whether the button can do something now.
    pub(in crate::workbench) fn can_commit(&self) -> bool {
        if self.git_update.is_some() || self.git_commit.running {
            return false;
        }
        let state = self.change_state();
        if state.merging || state.rebasing {
            return !state.conflicts;
        }
        self.has_changes_to_commit()
    }

    pub(super) fn change_state(&self) -> State {
        State::new(&self.git.changes, self.untracked(), &self.git.progress)
    }

    /// Something is staged, or a commit would offer to stage it.
    pub(super) fn has_changes_to_commit(&self) -> bool {
        let state = self.change_state();
        let offers =
            self.git_setting_on("enableSmartCommit") || self.git_setting_on("suggestSmartCommit");
        let only_tracked = self.git_setting_is("smartCommitChanges", "tracked");
        state.staged
            || offers
                && if only_tracked {
                    state.tracked
                } else {
                    state.changed
                }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_of_commands_say_what_they_do() {
        assert_eq!(parse("git.commit"), Some(Wish::default()));
        assert_eq!(parse("git.commitStaged"), Some(Wish::default()));
        let wish = parse("git.commitAllAmendNoVerify").unwrap();
        assert!(wish.all && wish.amend && wish.no_verify && !wish.sign_off && !wish.empty);
        let wish = parse("git.commitStagedSigned").unwrap();
        assert!(wish.sign_off && !wish.all);
        assert!(parse("git.commitEmptyNoVerify").unwrap().empty);
        assert_eq!(parse(AND_PUSH).unwrap().after, Some(After::Push));
        for id in ["git.commitMessageAccept", "git.checkout", "git.commits"] {
            assert_eq!(parse(id), None, "{id}");
        }
    }

    #[test]
    fn a_commit_asks_only_if_nothing_is_staged() {
        let new = State {
            changed: true,
            ..Default::default()
        };
        let edited = State {
            tracked: true,
            ..new
        };
        let wish = Wish::default();
        let all = Wish { all: true, ..wish };
        let amend = Wish {
            amend: true,
            ..wish
        };
        assert!(new.asks_for_all(wish) && edited.asks_for_all(wish));
        assert!(!new.asks_for_all(all) && !new.asks_for_all(amend));
        assert!(
            !State {
                staged: true,
                ..edited
            }
            .asks_for_all(wish)
        );
        // A rebase goes on, and new files do not matter for it.
        assert!(
            !State {
                rebasing: true,
                ..new
            }
            .asks_for_all(wish)
        );
        assert!(
            State {
                rebasing: true,
                ..edited
            }
            .asks_for_all(wish)
        );
        assert!(
            !State {
                merging: true,
                ..edited
            }
            .asks_for_all(wish)
        );
        let open = State {
            merging: true,
            conflicts: true,
            ..edited
        };
        assert!(open.asks_for_all(wish));

        assert!(State::default().has_nothing(all, false));
        assert!(edited.has_nothing(wish, false) && !edited.has_nothing(all, true));
        assert!(new.has_nothing(all, true) && !new.has_nothing(all, false));
        assert!(!State::default().has_nothing(amend, false));
        assert!(
            !State {
                merging: true,
                ..Default::default()
            }
            .has_nothing(wish, false)
        );
    }

    #[test]
    fn problems_count_by_source_and_severity() {
        let problem = |source: Option<&str>, severity: &str| host::Problem {
            source: source.map(Into::into),
            severity: severity.into(),
            ..Default::default()
        };
        let rules = |all: &[(&str, &str)]| {
            let all = all.iter().map(|(a, b)| (a.to_string(), b.to_string()));
            all.collect::<BTreeMap<_, _>>()
        };
        let usual = rules(&[("*", "error")]);
        assert!(counts(&problem(Some("ts"), "error"), &usual));
        assert!(!counts(&problem(Some("ts"), "warn"), &usual));
        assert!(!counts(&problem(None, "error"), &usual));
        let own = rules(&[("*", "error"), ("lint", "none"), ("ts", "warning")]);
        assert!(counts(&problem(Some("ts"), "warn"), &own));
        assert!(!counts(&problem(Some("lint"), "error"), &own));
        assert!(!counts(&problem(Some("ts"), "hint"), &own));
        assert!(counts(
            &problem(Some("x"), "hint"),
            &rules(&[("*", "hint")])
        ));
    }

    #[test]
    fn questions_name_a_single_file() {
        let one = ["a.txt".to_owned()];
        let two = ["a".to_owned(), "b".to_owned()];
        let text = Unsaved::Commit.question(&one);
        assert!(text.contains("in the commit if you proceed: a.txt.\n\n"));
        let text = Unsaved::Stash.question(&two);
        assert!(text.starts_with("There are 2 unsaved files.\n\n") && text.ends_with("stashing?"));
        assert!(problems_question(&one).contains("diagnostics: 'a.txt'."));
        assert!(problems_question(&two).starts_with("There are 2 files that have"));
    }
}
