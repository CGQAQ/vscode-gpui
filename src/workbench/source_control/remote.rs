//! Fetch, pull, push, and the remotes themselves.
use super::*;
use branch_names::sanitize;
use flow::{Flow, Step, Stop};
use ref_rows::{command, remotes as rows};
use repository::{
    refs::Kind,
    remotes::{Force, Pull, Push, Remote, Upstream, clashing_tags},
    tool::Reason,
};
use working::Busy;

const PLUS: char = '\u{ea60}';
const DOWNLOAD: char = '\u{eac2}';
/// A question names no more tags than this.
const TAGS: usize = 5;

fn tags_question(tags: &[String]) -> String {
    let more = tags.len().saturating_sub(TAGS);
    let mut names = tags[..tags.len() - more].join(", ");
    if more > 0 {
        names += &format!(" and {more} more");
    }
    format!(
        "Unable to pull from remote repository due to conflicting tag(s): {names}. Would you like to resolve the conflict by replacing the local tag(s)?"
    )
}

impl Flow {
    async fn remotes(&mut self, otherwise: &str) -> Step<Vec<Remote>> {
        let remotes = self.git(|git| git.remotes()).await?;
        if remotes.is_empty() {
            return Stop::warn(otherwise);
        }
        Ok(remotes)
    }

    fn branch(&mut self) -> Step<String> {
        match self.current()? {
            Some(branch) => Ok(branch),
            None => Stop::warn("Please check out a branch to push to a remote."),
        }
    }

    async fn upstream(&mut self) -> Step<Option<Upstream>> {
        let Some(branch) = self.current()? else {
            return Ok(None);
        };
        self.git(move |git| Ok(git.upstream(&branch))).await
    }

    /// Choose a remote, but only if there is more than one.
    async fn choose_remote(&mut self, placeholder: &str, mut all: Vec<Remote>) -> Step<String> {
        let row = match all.len() {
            1 => 0,
            _ => self.choose(placeholder, rows(&all)).await?.0,
        };
        Ok(all.swap_remove(row).name)
    }

    async fn add_remote(&mut self) -> Step<String> {
        let prompt = "Provide repository URL";
        let url = self.input(prompt, "Repository URL".into()).await?;
        let url = url.trim().to_owned();
        if url.is_empty() {
            return Err(Stop::Quiet);
        }
        let known = self.git(|git| git.remotes()).await?;
        let known: Vec<_> = known.into_iter().map(|remote| remote.name).collect();
        let check: quick_input::Check = Box::new(move |name| {
            let message = if sanitize(name, "-").is_empty() {
                "Remote name format invalid".into()
            } else if known.iter().any(|other| other == name) {
                format!("Remote \"{name}\" already exists.")
            } else {
                return None;
            };
            Some(host::InputValidation {
                message,
                severity: 3,
            })
        });
        let prompt = "Please provide a remote name";
        let name = self.input_from(
            prompt,
            "Remote name".into(),
            String::new(),
            None,
            Some(check),
        );
        let name = sanitize(&name.await?, "-");
        if name.is_empty() {
            return Err(Stop::Quiet);
        }
        let prune = self.is_on("pruneOnFetch")?;
        let new = name.clone();
        self.git(move |git| {
            git.add_remote(&new, &url)?;
            git.fetch(Some(&new), None, prune)
        })
        .await?;
        Ok(name)
    }

    async fn remove_remote(&mut self) -> Step {
        let mut all = self.git(|git| git.remotes()).await?;
        if all.is_empty() {
            return Err(Stop::Say("error", "Your repository has no remotes.".into()));
        }
        let (row, _) = self.choose("Pick a remote to remove", rows(&all)).await?;
        let name = all.swap_remove(row).name;
        self.git(move |git| git.remove_remote(&name)).await
    }

    async fn fetch(&mut self, prune: bool, all_of_them: bool) -> Step {
        let none = "This repository has no remotes configured to fetch from.";
        let mut all = self.remotes(none).await?;
        let usual = self.is_on("pruneOnFetch")?;
        if all_of_them {
            return self.git(move |git| git.fetch_all(usual)).await;
        }
        if prune || all.len() == 1 {
            let prune = prune || usual;
            return self.git(move |git| git.fetch(None, None, prune)).await;
        }
        if let Some(upstream) = self.upstream().await?
            && let Some(ix) = all.iter().position(|one| one.name == upstream.remote)
        {
            let own = all.remove(ix);
            all.insert(0, own);
        }
        let mut items = rows(&all);
        items.push(command(all.len(), "Fetch all remotes", DOWNLOAD));
        let (row, _) = self.choose("Select a remote to fetch", items).await?;
        self.git(move |git| match all.get(row) {
            Some(remote) => git.fetch(Some(&remote.name), None, usual),
            None => git.fetch_all(usual),
        })
        .await
    }

    async fn pull(&mut self, rebase: bool) -> Step {
        let none = "Your repository has no remotes configured to pull from.";
        self.remotes(none).await?;
        let from = self.upstream().await?;
        self.pull_from(rebase, from).await
    }

    async fn pull_other(&mut self) -> Step {
        let none = "Your repository has no remotes configured to pull from.";
        let remotes = self.remotes(none).await?;
        let placeholder = "Pick a remote to pull the branch from";
        let remote = self.choose_remote(placeholder, remotes).await?;
        let (look, refs) = (self.look()?, self.refs().await?);
        let start = format!("{remote}/");
        let mut items = look.rows(&refs, &[Kind::Remote], |item| {
            !item.is_remote_head() && item.name.starts_with(&start)
        });
        items.iter_mut().for_each(|item| item.group = None);
        let (row, _) = self.choose("Pick a branch to pull from", items).await?;
        let branch = refs[row].name[start.len()..].to_owned();
        let from = Some(Upstream { remote, branch });
        self.pull_from(false, from).await
    }

    async fn pull_from(&mut self, rebase: bool, from: Option<Upstream>) -> Step {
        if self.is_on("fetchOnPull")? {
            let prune = self.is_on("pruneOnFetch")?;
            self.git(move |git| git.fetch_all(prune)).await?;
        }
        self.check_rebased().await?;
        let how = Pull {
            rebase,
            tags: self.is_on("pullTags")?,
            auto_stash: self.is_on("autoStash")?,
            from,
        };
        self.wrote_files = true;
        let first = how.clone();
        let pull = self.git_as(Busy::Sync, move |git| git.pull(&first));
        let error = match pull.await {
            Err(Stop::Failed(error)) if error.reason == Reason::TagClash => error,
            done => return done,
        };
        let tags = clashing_tags(&error.stderr);
        let remote = how.from.as_ref().map(|from| from.remote.clone());
        let Some(remote) = remote.filter(|_| !tags.is_empty()) else {
            return Err(Stop::Failed(error));
        };
        if !self.is_on("replaceTagsWhenPull")? {
            let buttons = ["Replace Local Tag(s)", "Always Replace Local Tag(s)"];
            if self.ask(&tags_question(&tags), &buttons).await? == 1 {
                self.app(|app, _, cx| {
                    app.set_preference(false, "git.replaceTagsWhenPull", json!(true), cx);
                })?;
            }
        }
        self.git_as(Busy::Sync, move |git| {
            git.replace_tags(&remote, &tags)?;
            git.pull(&how)
        })
        .await
    }

    /// After a rebase somewhere else, a pull would bring each change twice.
    async fn check_rebased(&mut self) -> Step {
        if self.is_on("ignoreRebaseWarning")? {
            return Ok(());
        }
        let Some(branch) = self.current()? else {
            return Ok(());
        };
        let name = branch.clone();
        let rebased = self.git(move |git| Ok(git.looks_rebased(&name)));
        if !rebased.await? {
            return Ok(());
        }
        let text = format!(
            "It looks like the current branch \"{branch}\" might have been rebased. Are you sure you still want to pull into it?"
        );
        if self.ask(&text, &["Always Pull", "Pull"]).await? == 0 {
            self.app(|app, _, cx| {
                app.set_preference(false, "git.ignoreRebaseWarning", json!(true), cx);
            })?;
        }
        Ok(())
    }

    /// Whether the settings allow it, and the user wants it.
    async fn force(&mut self, wanted: bool) -> Step<Option<Force>> {
        if !wanted {
            return Ok(None);
        }
        if !self.is_on("allowForcePush")? {
            return Err(Stop::Say("error", "Force push is not allowed, please enable it with the \"git.allowForcePush\" setting.".into()));
        }
        let text = "You are about to force push your changes, this can be destructive and could inadvertently overwrite changes made by others.\n\nAre you sure to continue?";
        let buttons = ["OK", "OK, Don't Ask Again"];
        self.confirm("confirmForcePush", text, buttons).await?;
        Ok(Some(if self.is_on("useForcePushWithLease")? {
            Force::Lease {
                includes: self.is_on("useForcePushIfIncludes")?,
            }
        } else {
            Force::Always
        }))
    }

    async fn run_push(&mut self, how: Push) -> Step {
        let place = how.remote.clone().zip(how.target.clone());
        match self.git_as(Busy::Sync, move |git| git.push(&how)).await {
            Err(Stop::Failed(error)) => {
                // An extension can offer another way, such as a fork.
                let helped = match &place {
                    Some((remote, target)) => self.push_failed(remote, target, &error).await?,
                    None => false,
                };
                return if helped {
                    Ok(())
                } else {
                    Err(Stop::Failed(error))
                };
            }
            done => done?,
        }
        if self.is_on("showPushSuccessNotification")? {
            self.app(|app, _, cx| app.message("info", "Successfully pushed.", cx))?;
        }
        Ok(())
    }

    /// Only if there is somewhere to push to.
    async fn can_push(&mut self) -> Step {
        if !self.git(|git| git.remotes()).await?.is_empty() {
            return Ok(());
        }
        let text = "Your repository has no remotes configured to push to.";
        self.ask(text, &["Add Remote"]).await?;
        self.add_remote().await?;
        Err(Stop::Quiet)
    }

    /// Bring the branch to the remote that it follows.
    pub(super) async fn push(&mut self) -> Step {
        self.push_with(false).await
    }

    async fn push_with(&mut self, forced: bool) -> Step {
        self.can_push().await?;
        let force = self.force(forced).await?;
        let branch = self.branch()?;
        let mut how = Push {
            force,
            ..Default::default()
        };
        if let Some(upstream) = self.upstream().await? {
            how.target = Some(format!("{branch}:{}", upstream.branch));
            how.remote = Some(upstream.remote);
        }
        match self.run_push(how).await {
            Err(Stop::Failed(error)) if error.reason == Reason::NoUpstream => {}
            done => return done,
        }
        let text = format!(
            "The branch \"{branch}\" has no remote branch. Would you like to publish this branch?"
        );
        self.ask(&text, &["OK"]).await?;
        self.publish().await
    }

    async fn push_tags(&mut self, all: bool, forced: bool) -> Step {
        self.can_push().await?;
        let force = self.force(forced).await?;
        self.run_push(Push {
            force,
            tags: all,
            follow_tags: !all,
            ..Default::default()
        })
        .await
    }

    /// Choose where a branch goes, which can be a new remote.
    async fn choose_target(&mut self, branch: &str) -> Step<String> {
        let mut all = self.git(|git| git.remotes()).await?;
        let mut items = rows(&all);
        items.push(command(all.len(), "Add a new remote...", PLUS));
        let placeholder = format!("Pick a remote to publish the branch \"{branch}\" to:");
        let (row, _) = self.choose(&placeholder, items).await?;
        if row == all.len() {
            return self.add_remote().await;
        }
        Ok(all.swap_remove(row).name)
    }

    async fn push_to(&mut self, forced: bool) -> Step {
        self.can_push().await?;
        let force = self.force(forced).await?;
        let branch = self.branch()?;
        let remote = self.choose_target(&branch).await?;
        self.run_push(Push {
            force,
            remote: Some(remote),
            target: Some(branch),
            ..Default::default()
        })
        .await
    }

    /// Create the branch on a remote, and follow it from now on.
    async fn publish(&mut self) -> Step {
        let mut remotes = self.git(|git| git.remotes()).await?;
        let branch = self.branch()?;
        if remotes.is_empty() {
            if self.publish_somewhere(&branch).await? {
                return Ok(());
            }
            return Stop::warn("Your repository has no remotes configured to publish to.");
        }
        let remote = if remotes.len() == 1 {
            remotes.swap_remove(0).name
        } else {
            self.choose_target(&branch).await?
        };
        self.run_push(Push {
            follow: true,
            remote: Some(remote),
            target: Some(branch.clone()),
            ..Default::default()
        })
        .await?;
        let event = json!({"type": "gitUpdated", "root": self.root, "published": branch});
        self.app(|app, _, _| app.send(event))
    }

    /// Pull, and push if there is something that the remote does not have.
    pub(super) async fn sync(&mut self) -> Step {
        let rebase = self.is_on("rebaseWhenSync")?;
        self.sync_with(rebase).await
    }

    async fn sync_with(&mut self, rebase: bool) -> Step {
        let Some(upstream) = self.upstream().await? else {
            return self.push().await;
        };
        let branch = self.branch()?;
        let text = format!(
            "This action will pull and push commits from and to \"{}/{}\".",
            upstream.remote, upstream.branch
        );
        let buttons = ["OK", "OK, Don't Show Again"];
        self.confirm("confirmSync", &text, buttons).await?;
        let from = Some(upstream.clone());
        let title = "Syncing. Cancelling may cause serious damages to the repository";
        self.stoppable(title, async |flow| flow.pull_from(rebase, from).await)
            .await?;
        let other = upstream.clone();
        if !self.git(move |git| Ok(git.is_ahead(&other))).await? {
            return Ok(());
        }
        let follow_tags = self.is_on("followTagsWhenSync")?;
        self.run_push(Push {
            follow_tags,
            remote: Some(upstream.remote),
            target: Some(format!("{branch}:{}", upstream.branch)),
            ..Default::default()
        })
        .await
    }

    async fn delete_remote_tag(&mut self) -> Step {
        let remotes = self.git(|git| git.remotes()).await?;
        if remotes.is_empty() {
            let text = "Your repository has no remotes configured to push to.";
            return Err(Stop::Say("error", text.into()));
        }
        let placeholder = "Select a remote to delete a tag from";
        let remote = self.choose_remote(placeholder, remotes).await?;
        let look = self.look()?;
        let name = remote.clone();
        let tags = self.git(move |git| git.remote_tags(&name)).await?;
        let placeholder = "Select a remote tag to delete";
        if tags.is_empty() {
            let text = format!("Remote \"{remote}\" has no tags.");
            return self.nothing(placeholder, text).await;
        }
        let items = tags.iter().enumerate().map(|(handle, (name, commit))| {
            let short = look.short(commit);
            host::PickItem {
                handle,
                label: name.clone(),
                description: Some(format!("Remote tag at {short}")),
                ..Default::default()
            }
        });
        let (row, _) = self.choose(placeholder, items.collect()).await?;
        let name = &tags[row].0;
        let full = format!("refs/tags/{name}");
        self.delete_on_remote("tag", &remote, name, full).await
    }

    pub(super) async fn remote_command(&mut self, name: &str) -> Step {
        match name {
            "addRemote" => self.add_remote().await.map(|_| ()),
            "removeRemote" => self.remove_remote().await,
            "deleteRemoteTag" => self.delete_remote_tag().await,
            "fetch" => self.fetch(false, false).await,
            "fetchPrune" => self.fetch(true, false).await,
            "fetchAll" => self.fetch(false, true).await,
            "pull" => self.pull(false).await,
            "pullRebase" => self.pull(true).await,
            "pullFrom" => self.pull_other().await,
            "fetchRef" | "pullRef" => {
                // Only what the current branch follows.
                let Some(from) = self.upstream().await? else {
                    return Ok(());
                };
                if name == "pullRef" {
                    return self.pull_from(false, Some(from)).await;
                }
                let prune = self.is_on("pruneOnFetch")?;
                self.git(move |git| git.fetch(Some(&from.remote), Some(&from.branch), prune))
                    .await
            }
            "push" | "pushRef" => self.push_with(false).await,
            "pushForce" => self.push_with(true).await,
            "pushTags" => self.push_tags(true, false).await,
            "pushWithTags" => self.push_tags(false, false).await,
            "pushWithTagsForce" => self.push_tags(false, true).await,
            "pushTo" => self.push_to(false).await,
            "pushToForce" => self.push_to(true).await,
            "publish" => self.publish().await,
            "sync" => self.sync().await,
            "syncRebase" => self.sync_with(true).await,
            _ => Ok(()),
        }
    }
}

#[test]
fn a_question_names_only_some_tags() {
    let tags = |count| (1..=count).map(|ix| format!("v{ix}")).collect::<Vec<_>>();
    assert!(tags_question(&tags(2)).contains("tag(s): v1, v2. Would"));
    let many = tags_question(&tags(7));
    assert!(many.contains("tag(s): v1, v2, v3, v4, v5 and 2 more. Would"));
}
