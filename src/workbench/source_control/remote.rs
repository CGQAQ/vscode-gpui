//! Push, and pull with push, of the branch that is checked out.
use super::*;
use flow::{Flow, Step, Stop};

impl Flow {
    fn branch(&mut self) -> Step<String> {
        match self.app(|app, _, _| app.git.own_branch().map(str::to_owned))? {
            Some(branch) => Ok(branch),
            None => Stop::warn("Please check out a branch to push to a remote."),
        }
    }

    /// Bring the branch to the remote that it follows.
    pub(super) async fn push(&mut self) -> Step {
        if self.git(|git| git.remotes()).await?.is_empty() {
            return Stop::warn("Your repository has no remotes configured to push to.");
        }
        let branch = self.branch()?;
        let current = branch.clone();
        let upstream = self.git(move |git| Ok(git.upstream(&current))).await?;
        let Some(upstream) = upstream else {
            let text = format!(
                "The branch \"{branch}\" has no remote branch. Would you like to publish this branch?"
            );
            self.ask(&text, &["OK"]).await?;
            return self.publish(branch).await;
        };
        let target = format!("{branch}:{}", upstream.branch);
        self.git(move |git| git.push(&upstream.remote, &target, false))
            .await
    }

    async fn publish(&mut self, branch: String) -> Step {
        let mut remotes = self.git(|git| git.remotes()).await?;
        let index = if remotes.len() == 1 {
            0
        } else {
            let text = format!("Pick a remote to publish the branch \"{branch}\" to:");
            self.pick(text, &remotes).await?
        };
        let remote = remotes.swap_remove(index);
        self.git(move |git| git.push(&remote, &branch, true)).await
    }

    /// Pull, and push if there is something that the remote does not have.
    pub(super) async fn sync(&mut self) -> Step {
        let branch = self.branch()?;
        let current = branch.clone();
        let upstream = self.git(move |git| Ok(git.upstream(&current))).await?;
        let Some(upstream) = upstream else {
            return self.push().await;
        };
        let text = format!(
            "This action will pull and push commits from and to \"{}/{}\".",
            upstream.remote, upstream.branch
        );
        let buttons = ["OK", "OK, Don't Show Again"];
        self.confirm("confirmSync", &text, buttons).await?;
        self.wrote_files = true;
        self.git(move |git| {
            git.pull(&upstream)?;
            if !git.is_ahead(&upstream) {
                return Ok(());
            }
            let target = format!("{branch}:{}", upstream.branch);
            git.push(&upstream.remote, &target, false)
        })
        .await
    }
}
