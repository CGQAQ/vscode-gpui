//! Put changes aside, and bring them back.
use super::*;
use commits::Unsaved;
use flow::{Flow, Step, Stop};
use repository::refs::Stash;

fn drop_all_question(count: usize) -> String {
    let there = if count == 1 {
        "is 1 stash".into()
    } else {
        format!("are {count} stashes")
    };
    format!(
        "Are you sure you want to drop ALL stashes? There {there} that will be subject to pruning, and MAY BE IMPOSSIBLE TO RECOVER."
    )
}

impl Flow {
    pub(super) async fn stash(&mut self, untracked: bool, only_staged: bool) -> Step {
        let changes = self.changes()?;
        let staged = changes.iter().any(|change| change.staged);
        let mut others = changes.iter().filter(|change| !change.staged);
        let other = others.any(|change| untracked || !change.is_untracked());
        if only_staged && !staged {
            return Stop::info("There are no staged changes to stash.");
        }
        if !staged && !other {
            return Stop::info("There are no changes to stash.");
        }
        self.save_first(&changes, Unsaved::Stash).await?;
        let message = self.app(|app, _, cx| {
            let text = app.git_commit.input.read(cx).value();
            let wanted = app.git_setting_on("useCommitInputAsStashMessage")
                && text != app.git.progress.template;
            if wanted {
                text.to_string()
            } else {
                String::new()
            }
        })?;
        let prompt = "Optionally provide a stash message";
        let message = self
            .input_from(prompt, "Stash message".into(), message, None, None)
            .await?;
        self.wrote_files = true;
        let done = self.git(move |git| git.stash(&message, untracked, only_staged));
        match done.await {
            Err(Stop::Failed(error))
                if error
                    .stderr
                    .contains("You do not have the initial commit yet") =>
            {
                Stop::info(
                    "The repository does not have any commits. Please make an initial commit before creating a stash.",
                )
            }
            done => done,
        }
    }

    async fn pick_stash(&mut self, placeholder: &str) -> Step<Stash> {
        Ok(self.pick_numbered_stash(placeholder).await?.1)
    }

    async fn pick_numbered_stash(&mut self, placeholder: &str) -> Step<(usize, Stash)> {
        let look = self.look()?;
        let mut stashes = self.git(|git| git.stashes()).await?;
        if stashes.is_empty() {
            let text = "This repository has no stashes.".into();
            return self.nothing(placeholder, text).await;
        }
        let rows = stashes.iter().enumerate();
        let rows = rows.map(|(ix, stash)| look.stash(ix, stash)).collect();
        let (row, _) = self.choose(placeholder, rows).await?;
        Ok((row, stashes.swap_remove(row)))
    }

    pub(super) async fn unstash(&mut self, stash: Stash, pops: bool) -> Step {
        self.wrote_files = true;
        self.git(move |git| git.unstash(&stash, pops)).await
    }

    async fn all_stashes(&mut self) -> Step<Vec<Stash>> {
        let stashes = self.git(|git| git.stashes()).await?;
        if stashes.is_empty() {
            return Stop::info("There are no stashes in the repository.");
        }
        Ok(stashes)
    }

    pub(super) async fn unstash_latest(&mut self, pops: bool) -> Step {
        let latest = self.all_stashes().await?.swap_remove(0);
        self.unstash(latest, pops).await
    }

    pub(super) async fn drop_stash(&mut self, stash: Option<Stash>) -> Step {
        let stash = match stash {
            Some(stash) => stash,
            None => self.pick_stash("Pick a stash to drop").await?,
        };
        let text = format!("Are you sure you want to drop the stash: {}?", stash.text);
        self.ask(&text, &["Yes"]).await?;
        self.git(move |git| git.drop_stash(&stash)).await
    }

    async fn drop_all_stashes(&mut self) -> Step {
        let count = self.all_stashes().await?.len();
        self.ask(&drop_all_question(count), &["Yes"]).await?;
        self.git(|git| git.drop_stashes()).await
    }

    /// Compare the files of a stash with the commit below it.
    pub(super) async fn view_stash(&mut self, stash: Option<Stash>) -> Step {
        let (number, stash) = match stash {
            Some(stash) => {
                let all = self.git(|git| git.stashes()).await?;
                let number = all.iter().position(|other| other.commit == stash.commit);
                (number.unwrap_or_default(), stash)
            }
            None => self.pick_numbered_stash("Pick a stash to view").await?,
        };
        let span = several::Span {
            root: self.root.clone(),
            title: format!("Git Stash #{number}: {}", stash.text),
            scheme: "git-stash",
            parts: stash.parts(),
            reveal: None,
        };
        self.app(|app, w, cx| app.view_span(span, w, cx))
    }

    pub(super) async fn stash_command(&mut self, name: &str) -> Step {
        match name {
            "stash" => self.stash(false, false).await,
            "stashStaged" => self.stash(false, true).await,
            "stashIncludeUntracked" => self.stash(true, false).await,
            "stashPop" => {
                let stash = self.pick_stash("Pick a stash to pop").await?;
                self.unstash(stash, true).await
            }
            "stashApply" => {
                let stash = self.pick_stash("Pick a stash to apply").await?;
                self.unstash(stash, false).await
            }
            "stashPopLatest" => self.unstash_latest(true).await,
            "stashApplyLatest" => self.unstash_latest(false).await,
            "stashDrop" => self.drop_stash(None).await,
            "stashDropAll" => self.drop_all_stashes().await,
            _ => self.view_stash(None).await,
        }
    }
}

#[test]
fn a_question_counts_the_stashes() {
    let one = drop_all_question(1);
    assert!(
        one.contains("? There is 1 stash that will be subject"),
        "{one}"
    );
    let two = drop_all_question(2);
    assert!(two.contains("? There are 2 stashes that will be"), "{two}");
}
