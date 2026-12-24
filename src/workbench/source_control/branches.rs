//! The commands for branches and tags, and what a merge or a rebase needs.
use super::*;
use branch_names::{Rules, sanitize};
use flow::{Flow, Step, Stop};
use ref_rows::{Look, command};
use repository::{
    refs::{Kind, Ref},
    tool::Reason,
};
use std::collections::BTreeSet;
use working::Busy;

const PLUS: char = '\u{ea60}';
const DETACH: char = '\u{ead0}';
const LOCK: char = '\u{ea75}';

pub(super) const ALL: [Kind; 3] = [Kind::Branch, Kind::Remote, Kind::Tag];

/// The names without `git.`
const IDS: [&str; 47] = [
    "checkout",
    "checkoutDetached",
    "branch",
    "branchFrom",
    "renameBranch",
    "deleteBranch",
    "deleteRemoteBranch",
    "merge",
    "mergeAbort",
    "rebase",
    "rebaseAbort",
    "cherryPick",
    "cherryPickAbort",
    "createTag",
    "deleteTag",
    "deleteRemoteTag",
    "addRemote",
    "removeRemote",
    "fetch",
    "fetchPrune",
    "fetchAll",
    "fetchRef",
    "pull",
    "pullRebase",
    "pullFrom",
    "pullRef",
    "push",
    "pushForce",
    "pushRef",
    "pushTo",
    "pushToForce",
    "pushTags",
    "pushWithTags",
    "pushWithTagsForce",
    "sync",
    "syncRebase",
    "publish",
    "stash",
    "stashStaged",
    "stashIncludeUntracked",
    "stashPop",
    "stashPopLatest",
    "stashApply",
    "stashApplyLatest",
    "stashDrop",
    "stashDropAll",
    "stashView",
];

pub(in crate::workbench) fn handles(id: &str) -> bool {
    let name = id.strip_prefix("git.");
    name.is_some_and(|name| IDS.contains(&name))
}

/// The kinds that `git.checkoutType` names. It can also be a single word.
fn checkout_kinds(setting: &Value) -> Vec<Kind> {
    let kind = |name: &str| match name {
        "local" => Some(Kind::Branch),
        "remote" => Some(Kind::Remote),
        "tags" => Some(Kind::Tag),
        _ => None,
    };
    let names = match setting {
        Value::Array(names) => names.iter().filter_map(Value::as_str).collect(),
        Value::String(name) if name != "all" => vec![name.as_str()],
        _ => vec![],
    };
    if names.is_empty() {
        return ALL.into();
    }
    names.into_iter().filter_map(kind).collect()
}

/// Whether a branch is the current one, or what that one follows.
fn is_current(item: &Ref, refs: &[Ref], current: Option<&str>) -> bool {
    let is_it = |other: &&Ref| other.kind == Kind::Branch && Some(&*other.name) == current;
    let Some(own) = refs.iter().find(is_it) else {
        return false;
    };
    item == own
        || item.kind == Kind::Remote && own.upstream == format!("refs/remotes/{}", item.name)
}

/// What to check out for a name, and how. A branch of a remote gets a local
/// one, unless there is one already.
fn target(item: &Ref, refs: &[Ref]) -> (String, &'static [&'static str]) {
    match (item.kind, follower(item, refs)) {
        (Kind::Remote, Some(branch)) => (branch.name.clone(), &[]),
        (Kind::Remote, None) => (item.name.clone(), &["--track"]),
        _ => (item.name.clone(), &[]),
    }
}

/// The local branch that follows one of a remote.
fn follower<'a>(item: &Ref, refs: &'a [Ref]) -> Option<&'a Ref> {
    let full = format!("refs/remotes/{}", item.name);
    let mut refs = refs.iter();
    refs.find(|other| other.kind == Kind::Branch && other.upstream == full)
}

impl Flow {
    pub(super) fn look(&mut self) -> Step<Look> {
        self.app(|app, _, _| app.reference_look())
    }

    pub(super) async fn refs(&mut self) -> Step<Vec<Ref>> {
        let by_name =
            self.app(|app, _, _| app.git_setting_is("branchSortOrder", "alphabetically"))?;
        self.git(move |git| git.refs(by_name)).await
    }

    pub(super) fn current(&mut self) -> Step<Option<String>> {
        self.app(|app, _, _| app.git.own_branch().map(str::to_owned))
    }

    /// Choose one of all branches and tags, except the current branch.
    async fn choose_other(&mut self, placeholder: &str, kinds: &[Kind]) -> Step<Ref> {
        let (look, mut refs) = (self.look()?, self.refs().await?);
        let current = self.current()?;
        let rows = look.rows(&refs, kinds, |item| {
            !item.is_remote_head() && !is_current(item, &refs, current.as_deref())
        });
        let (row, _) = self.choose(placeholder, rows).await?;
        Ok(refs.swap_remove(row))
    }

    async fn checkout(&mut self, mut detached: bool) -> Step {
        let (look, refs) = (self.look()?, self.refs().await?);
        let kinds = self.app(|app, _, _| checkout_kinds(app.git_setting("checkoutType")))?;
        let locked: BTreeSet<_> = self.app(|app, _, _| {
            let locked = |item: &Ref| {
                let known = app.git.tracking.remotes.iter();
                let mut known = known.map(|remote| remote.name.as_str());
                let full = item.upstream.strip_prefix("refs/remotes/");
                let is_its = |name: &&str| {
                    let rest = full.and_then(|full| full.strip_prefix(name));
                    rest.is_some_and(|rest| rest.starts_with('/'))
                };
                let remote = known.find(is_its);
                item.kind == Kind::Branch
                    && app.protects_branch_in(app.git_root(), &item.name, remote)
            };
            let all = refs.iter().enumerate();
            all.filter(|(_, item)| locked(item))
                .map(|(ix, _)| ix)
                .collect()
        })?;
        let (new, new_from, detach) = (refs.len(), refs.len() + 1, refs.len() + 2);
        let row = loop {
            let (placeholder, mut rows) = if detached {
                ("Select a branch to checkout in detached mode", vec![])
            } else {
                let rows = vec![
                    command(new, "Create new branch...", PLUS),
                    command(new_from, "Create new branch from...", PLUS),
                    command(detach, "Checkout detached...", DETACH),
                ];
                ("Select a branch or tag to checkout", rows)
            };
            let mut kinds = kinds.clone();
            kinds.retain(|kind| !detached || *kind != Kind::Tag);
            rows.extend(look.rows(&refs, &kinds, |item| detached || !item.is_remote_head()));
            for row in rows.iter_mut().filter(|row| locked.contains(&row.handle)) {
                row.glyph = Some(icons::drawn(LOCK));
            }
            let (row, typed) = self.choose(placeholder, rows).await?;
            if row == detach {
                detached = true;
            } else if row == new {
                return self.new_branch(Some(typed), "HEAD").await;
            } else if row == new_from {
                return self.new_branch_from(Some(typed)).await;
            } else {
                break row;
            }
        };
        let item = &refs[row];
        let (target, how) = match detached {
            true => (item.commit.clone(), &["--detach"][..]),
            false => target(item, &refs),
        };
        if !detached && item.kind == Kind::Branch && self.is_on("pullBeforeCheckout")? {
            self.move_forward(target.clone()).await?;
        }
        self.wrote_files = true;
        match self.switch(target.clone(), how).await {
            Err(Stop::Failed(error)) if error.reason == Reason::DirtyWorktree => {}
            Err(Stop::Failed(error)) if error.reason == Reason::InWorktree => {
                return self.used_elsewhere(error).await;
            }
            done => return done,
        }
        let text = "Your local changes would be overwritten by checkout.";
        let buttons = ["Stash & Checkout", "Migrate Changes", "Force Checkout"];
        match self.ask(text, &buttons).await? {
            2 => {
                self.discard_all().await?;
                self.switch(target, how).await
            }
            answer => {
                self.stash(true, false).await?;
                self.switch(target, how).await?;
                if answer == 1 {
                    self.unstash_latest(true).await?;
                }
                Ok(())
            }
        }
    }

    /// Check out a branch or a tag that a commit has.
    pub(super) async fn checkout_name(&mut self, name: String, kind: graph::RefKind) -> Step {
        let kind = match kind {
            graph::RefKind::Branch => Kind::Branch,
            graph::RefKind::Remote => Kind::Remote,
            _ => Kind::Tag,
        };
        let refs = self.refs().await?;
        let mut all = refs.iter();
        let Some(item) = all.find(|item| item.kind == kind && item.name == name) else {
            return Ok(());
        };
        let (target, how) = target(item, &refs);
        if how.is_empty() && kind != Kind::Tag && self.is_on("pullBeforeCheckout")? {
            self.move_forward(target.clone()).await?;
        }
        self.wrote_files = true;
        self.switch(target, how).await
    }

    pub(super) async fn switch(&mut self, target: String, how: &[&'static str]) -> Step {
        self.did = Some("checkout");
        let how = how.to_vec();
        self.git_as(Busy::Checkout, move |git| git.checkout(&target, &how))
            .await
    }

    /// Bring a branch to where its remote is, if nothing is lost by that.
    async fn move_forward(&mut self, branch: String) -> Step {
        self.git(move |git| {
            if let Some(upstream) = git.upstream(&branch) {
                let spec = format!("{}:{branch}", upstream.branch);
                // Without the remote the branch is as good as before.
                let _ = git.fetch(Some(&upstream.remote), Some(&spec), false);
            }
            Ok(())
        })
        .await
    }

    pub(super) async fn ask_branch_name(&mut self, current: Option<String>) -> Step<String> {
        let refs = self.refs().await?;
        let branches = refs.into_iter().filter(|item| item.kind == Kind::Branch);
        let taken: Vec<_> = branches.map(|item| item.name).collect();
        let rules = self.app(|app, _, _| app.branch_rules())?;
        let value = current.unwrap_or_else(|| rules.proposal(&taken));
        let units = |text: &str| text.encode_utf16().count();
        let selection =
            (value.starts_with(&rules.prefix)).then(|| [units(&rules.prefix), units(&value)]);
        let space = rules.space.clone();
        let check: quick_input::Check = Box::new(move |name| rules.check(name, &taken));
        let prompt = "Please provide a new branch name";
        let name = self.input_from(prompt, "Branch name".into(), value, selection, Some(check));
        let name = sanitize(&name.await?, &space);
        if name.is_empty() {
            return Err(Stop::Quiet);
        }
        Ok(name)
    }

    /// Create a branch and check it out. Typed text is a name already.
    pub(super) async fn new_branch(&mut self, typed: Option<String>, from: &str) -> Step {
        let name = match typed.filter(|name| !name.is_empty()) {
            Some(name) => {
                let space = self.app(|app, _, _| app.branch_rules().space)?;
                sanitize(&name, &space)
            }
            None => self.ask_branch_name(None).await?,
        };
        let from = from.to_owned();
        self.wrote_files |= from != "HEAD";
        self.git(move |git| git.create_branch(&name, &from)).await
    }

    async fn new_branch_from(&mut self, typed: Option<String>) -> Step {
        let (look, refs) = (self.look()?, self.refs().await?);
        let commit = self.app(|app, _, _| app.git.head().to_owned())?;
        let mut rows = vec![host::PickItem {
            handle: refs.len(),
            label: "HEAD".into(),
            description: Some(look.short(&commit).to_owned()),
            always_show: true,
            ..Default::default()
        }];
        rows.extend(look.rows(&refs, &ALL, |item| !item.is_remote_head()));
        let placeholder = "Select a ref to create the branch from";
        let (row, _) = self.choose(placeholder, rows).await?;
        let from = refs.get(row).map_or("HEAD", |item| item.name.as_str());
        self.new_branch(typed, from).await
    }

    async fn rename_branch(&mut self) -> Step {
        let current = self.current()?;
        let name = self.ask_branch_name(current).await?;
        let new = name.clone();
        let done = self.git(move |git| git.rename_branch(&new)).await;
        match done {
            Err(Stop::Failed(error)) if error.reason == Reason::NameTaken => {
                let text = format!("A branch named \"{name}\" already exists");
                Err(Stop::Say("error", text))
            }
            done => done,
        }
    }

    pub(super) async fn delete_branch(&mut self, name: Option<String>) -> Step {
        let name = match name {
            Some(name) => name,
            None => {
                let placeholder = "Select a branch to delete";
                self.choose_other(placeholder, &[Kind::Branch]).await?.name
            }
        };
        let branch = name.clone();
        let done = self.git(move |git| git.delete_branch(&branch, false)).await;
        match done {
            Err(Stop::Failed(error)) if error.reason == Reason::NotMerged => {}
            done => return done,
        }
        let text = format!("The branch \"{name}\" is not fully merged. Delete anyway?");
        self.ask(&text, &["Delete Branch"]).await?;
        self.git(move |git| git.delete_branch(&name, true)).await
    }

    async fn delete_remote_branch(&mut self) -> Step {
        let placeholder = "Select a remote branch to delete";
        let item = self.choose_other(placeholder, &[Kind::Remote]).await?;
        let Some((remote, name)) = item.remote() else {
            return Ok(());
        };
        let full = format!("refs/heads/{name}");
        self.delete_on_remote("branch", remote, name, full).await
    }

    /// Others can have nothing else that keeps these commits.
    pub(super) async fn delete_on_remote(
        &mut self,
        what: &str,
        remote: &str,
        name: &str,
        full: String,
    ) -> Step {
        let text = format!(
            "Are you sure you want to delete the {what} \"{name}\" of the remote \"{remote}\"?\n\nThis deletes it for everybody who uses this remote."
        );
        let button = if what == "tag" {
            "Delete Tag"
        } else {
            "Delete Branch"
        };
        self.ask(&text, &[button]).await?;
        let remote = remote.to_owned();
        self.git(move |git| git.delete_remote_ref(&remote, &full))
            .await
    }

    async fn merge(&mut self) -> Step {
        let placeholder = "Select a branch or tag to merge from";
        let item = self.choose_other(placeholder, &ALL).await?;
        self.merge_from(item.name).await
    }

    pub(super) async fn merge_from(&mut self, name: String) -> Step {
        let sign = self.is_on("enableCommitSigning")?;
        self.wrote_files = true;
        self.git(move |git| git.merge(&name, sign)).await
    }

    async fn rebase(&mut self) -> Step {
        let (look, refs) = (self.look()?, self.refs().await?);
        let current = self.current()?;
        let own = |item: &Ref| is_current(item, &refs, current.as_deref());
        let upstream = |item: &Ref| item.kind == Kind::Remote && own(item);
        let mut rows = vec![];
        if let Some(ix) = refs.iter().position(upstream) {
            rows.push(host::PickItem {
                description: Some("(upstream)".into()),
                ..look.row(ix, &refs[ix])
            });
        }
        rows.extend(look.rows(&refs, &[Kind::Branch, Kind::Remote], |item| {
            !item.is_remote_head() && !own(item)
        }));
        let placeholder = "Select a branch to rebase onto";
        let (row, _) = self.choose(placeholder, rows).await?;
        self.rebase_onto(refs[row].name.clone()).await
    }

    pub(super) async fn rebase_onto(&mut self, onto: String) -> Step {
        self.wrote_files = true;
        self.git(move |git| git.rebase(&onto)).await
    }

    /// Going back throws away what somebody has done about conflicts.
    async fn abort(&mut self, what: &'static str) -> Step {
        let progress = self.app(|app, _, _| app.git.progress.clone())?;
        let waits = match what {
            "merge" => progress.merging,
            "rebase" => progress.rebasing.is_some(),
            _ => progress.picking,
        };
        if !waits {
            return Stop::info(format!("No {what} in progress."));
        }
        let text = format!(
            "Are you sure you want to abort the {what}?\n\nThis also discards what you have changed since it stopped."
        );
        let button = match what {
            "merge" => "Abort Merge",
            "rebase" => "Abort Rebase",
            _ => "Abort Cherry Pick",
        };
        self.ask(&text, &[button]).await?;
        self.wrote_files = true;
        self.git(move |git| git.abort(what)).await
    }

    pub(super) async fn cherry_pick(&mut self, commit: Option<String>) -> Step {
        let commit = match commit {
            Some(commit) => commit,
            None => {
                let prompt = "Please provide the commit hash";
                self.input(prompt, "Commit Hash".into()).await?
            }
        };
        let commit = commit.trim().to_owned();
        if commit.is_empty() {
            return Ok(());
        }
        self.wrote_files = true;
        self.git(move |git| git.cherry_pick(&commit)).await
    }

    /// Name a commit, or the current one.
    pub(super) async fn create_tag(&mut self, at: Option<String>) -> Step {
        let prompt = "Please provide a tag name";
        let name = self.input(prompt, "Tag name".into()).await?;
        if name.is_empty() {
            return Ok(());
        }
        let prompt = "Please provide a message to annotate the tag";
        let message = self.input(prompt, "Message".into()).await?;
        let name = sanitize(&name, "-");
        self.git(move |git| git.create_tag(&name, &message, at.as_deref()))
            .await
    }

    async fn delete_tag(&mut self) -> Step {
        let (look, refs) = (self.look()?, self.refs().await?);
        let placeholder = "Select a tag to delete";
        let mut rows = look.rows(&refs, &[Kind::Tag], |_| true);
        if rows.is_empty() {
            let text = "This repository has no tags.".into();
            return self.nothing(placeholder, text).await;
        }
        // All of them are tags.
        rows.iter_mut().for_each(|row| row.group = None);
        let (row, _) = self.choose(placeholder, rows).await?;
        let name = refs[row].name.clone();
        self.git(move |git| git.delete_tag(&name)).await
    }

    async fn run_named(&mut self, id: &str, text: Option<String>) -> Step {
        let name = id.strip_prefix("git.").unwrap_or(id);
        match name {
            "checkout" | "checkoutDetached" => {
                let detached = name == "checkoutDetached";
                let Some(target) = text else {
                    return self.checkout(detached).await;
                };
                self.wrote_files = true;
                let how: &[&str] = if detached { &["--detach"] } else { &[] };
                self.switch(target, how).await
            }
            "branch" => self.new_branch(None, "HEAD").await,
            "branchFrom" => self.new_branch_from(None).await,
            "renameBranch" => self.rename_branch().await,
            "deleteBranch" => self.delete_branch(text).await,
            "deleteRemoteBranch" => self.delete_remote_branch().await,
            "merge" => self.merge().await,
            "mergeAbort" => self.abort("merge").await,
            "rebase" => self.rebase().await,
            "rebaseAbort" => self.abort("rebase").await,
            "cherryPick" => self.cherry_pick(text).await,
            "cherryPickAbort" => self.abort("cherry-pick").await,
            "createTag" => self.create_tag(None).await,
            "deleteTag" => self.delete_tag().await,
            _ if name.starts_with("stash") => self.stash_command(name).await,
            _ => self.remote_command(name).await,
        }
    }
}

impl Workbench {
    pub(in crate::workbench) fn reference_look(&self) -> Look {
        Look {
            details: self.git_setting_on("showReferenceDetails"),
            length: self.git_number("commitShortHashLength").clamp(7, 64),
            now: jiff::Timestamp::now().as_second(),
        }
    }

    /// Some extensions name a branch or a commit.
    pub(super) fn branch_command(
        &mut self,
        id: &str,
        text: Option<String>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = id.to_owned();
        self.git_flow(w, cx, async move |flow| flow.run_named(&id, text).await);
    }

    pub(super) fn branch_rules(&self) -> Rules {
        self.branch_rules_in(self.git_root())
    }

    pub(super) fn branch_rules_in(&self, root: &Path) -> Rules {
        let text = |key| self.git_setting_in(root, key).as_str().map(str::to_owned);
        let words = self
            .git_setting_in(root, "branchRandomName.dictionary")
            .as_array();
        let words = words.filter(|_| self.git_setting_on("branchRandomName.enable"));
        Rules {
            prefix: text("branchPrefix").unwrap_or_default(),
            space: text("branchWhitespaceChar").unwrap_or_else(|| "-".into()),
            pattern: text("branchValidationRegex").unwrap_or_default(),
            words: (words.into_iter().flatten())
                .filter_map(|word| word.as_str().map(str::to_owned))
                .collect(),
        }
    }

    /// Whether such a command can do something now.
    pub(super) fn branch_command_fits(&self, id: &str) -> bool {
        let progress = &self.git.progress;
        match id {
            "git.mergeAbort" => progress.merging,
            "git.rebaseAbort" => progress.rebasing.is_some(),
            "git.cherryPickAbort" => progress.picking,
            "git.pushForce" | "git.pushToForce" | "git.pushWithTagsForce" => {
                self.git_setting_on("allowForcePush")
            }
            _ => true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_setting_names_what_a_checkout_offers() {
        assert_eq!(checkout_kinds(&Value::Null), ALL);
        assert_eq!(checkout_kinds(&json!([])), ALL);
        assert_eq!(checkout_kinds(&json!("all")), ALL);
        assert_eq!(checkout_kinds(&json!("tags")), [Kind::Tag]);
        let own = json!(["remote", "x", "local"]);
        assert_eq!(checkout_kinds(&own), [Kind::Remote, Kind::Branch]);
    }

    #[test]
    fn the_current_branch_and_its_upstream_are_known() {
        let new = |kind, name: &str, upstream: &str| Ref {
            kind,
            name: name.into(),
            commit: "a".into(),
            author: String::new(),
            subject: String::new(),
            time: 0,
            upstream: upstream.into(),
            apart: None,
        };
        let refs = [
            new(Kind::Branch, "main", "refs/remotes/origin/main"),
            new(Kind::Remote, "origin/main", ""),
            new(Kind::Remote, "origin/topic", ""),
            new(Kind::Tag, "main", ""),
        ];
        let current = |name| refs.each_ref().map(|item| is_current(item, &refs, name));
        assert_eq!(current(Some("main")), [true, true, false, false]);
        assert_eq!(current(None), [false; 4]);
        assert_eq!(follower(&refs[1], &refs), Some(&refs[0]));
        assert_eq!(follower(&refs[2], &refs), None);
        // A branch of a remote never leaves HEAD without a branch.
        let targets = refs.each_ref().map(|item| target(item, &refs));
        let how = targets.each_ref().map(|(name, how)| (&**name, how.len()));
        let expected = [("main", 0), ("main", 0), ("origin/topic", 1), ("main", 0)];
        assert_eq!(how, expected);
    }
}
