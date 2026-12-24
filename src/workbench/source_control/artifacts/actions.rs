//! What the rows below a repository can do.
use super::*;
use flow::{Flow, Step};
use gpui::ClipboardItem;

const START: &str = "git.repositories.";

/// The names without the start that all of them have.
const IDS: [&str; 26] = [
    "createBranch",
    "createTag",
    "createWorktree",
    "checkout",
    "checkoutDetached",
    "merge",
    "rebase",
    "createFrom",
    "deleteBranch",
    "deleteTag",
    "compareRef",
    "copyBranchName",
    "copyTagName",
    "copyCommitHash",
    "stashView",
    "stashApply",
    "stashPop",
    "stashDrop",
    "copyStashName",
    "stashCopyBranchName",
    "openWorktree",
    "openWorktreeInNewWindow",
    "deleteWorktree",
    "worktreeCopyBranchName",
    "worktreeCopyCommitHash",
    "worktreeCopyPath",
];

pub(in crate::workbench) fn handles(id: &str) -> bool {
    let name = id.strip_prefix(START);
    name.is_some_and(|name| IDS.contains(&name))
}

impl Flow {
    async fn act_on(&mut self, name: &str, item: Item) -> Step {
        let kind = match name {
            "deleteTag" => "tag",
            _ => "branch",
        };
        match (name, item.what) {
            ("checkout" | "checkoutDetached", What::Ref(item)) => {
                let how: &[_] = match name {
                    "checkout" => &[],
                    _ => &["--detach"],
                };
                self.wrote_files = true;
                self.switch(item.name, how).await
            }
            ("merge", What::Ref(item)) => self.merge_from(item.name).await,
            ("rebase", What::Ref(item)) => self.rebase_onto(item.name).await,
            ("createFrom", What::Ref(_)) => self.new_branch(None, &item.id).await,
            ("deleteBranch" | "deleteTag", What::Ref(item)) => {
                let name = item.name;
                let text = format!(
                    "Are you sure you want to delete {kind} \"{name}\"? This action will permanently remove the {kind} reference from the repository."
                );
                if kind == "tag" {
                    self.ask(&text, &["Delete Tag"]).await?;
                    self.git(move |git| git.delete_tag(&name)).await
                } else {
                    self.ask(&text, &["Delete Branch"]).await?;
                    self.delete_branch(Some(name)).await
                }
            }
            ("stashView", What::Stash(stash)) => self.view_stash(Some(stash)).await,
            ("stashApply", What::Stash(stash)) => self.unstash(stash, false).await,
            ("stashPop", What::Stash(stash)) => self.unstash(stash, true).await,
            ("stashDrop", What::Stash(stash)) => self.drop_stash(Some(stash)).await,
            _ => Ok(()),
        }
    }
}

impl Workbench {
    /// The item in the row that the keys act on, and its repository.
    pub(in crate::workbench) fn artifact(&self) -> Option<(usize, &Item)> {
        let Some(Id::Git(repo)) = self.repositories.at else {
            return None;
        };
        let Some(Part::Item(group, id)) = &self.repositories.part else {
            return None;
        };
        let mut items = self.repositories.artifacts.items(repo, *group)?.iter();
        Some((repo, items.find(|item| item.id == *id)?))
    }

    /// Whether it is what the repository has checked out.
    pub(in crate::workbench) fn is_checked_out(&self, repo: usize, item: &Item) -> bool {
        let Some(known) = self.repositories.get(repo) else {
            return false;
        };
        let git = self.state_of(known);
        match &item.what {
            What::Ref(item) if item.kind == Kind::Branch => {
                git.own_branch() == Some(item.name.as_str())
            }
            What::Ref(tag) if git.own_branch().is_none() && tag.commit == git.head() => {
                // Only the first one of several gives the commit its name.
                let tags = self.repositories.artifacts.items(repo, Group::Tags);
                let mut same = tags.into_iter().flatten();
                same.find(|other| other.commit() == tag.commit) == Some(item)
            }
            _ => false,
        }
    }

    pub(in crate::workbench) fn artifact_command(
        &mut self,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let name = id.strip_prefix(START).unwrap_or(id).to_owned();
        let part = self.repositories.part.clone();
        let Some(Id::Git(repo)) = self.repositories.at.or(self.shown_repository()) else {
            return;
        };
        let item = self.artifact().map(|(_, item)| item.clone());
        if let Some(item) = &item {
            let text = match name.as_str() {
                "copyBranchName" | "copyTagName" | "copyStashName" => Some(item.name.as_str()),
                "copyCommitHash" | "worktreeCopyCommitHash" => Some(item.commit()),
                "stashCopyBranchName" | "worktreeCopyBranchName" => item.branch(),
                "worktreeCopyPath" => Some(item.id.as_str()),
                _ => None,
            };
            if let Some(text) = text {
                let text = ClipboardItem::new_string(text.to_owned());
                return clipboard::put(text, cx);
            }
        }
        if name.contains("opy") || self.git_is_busy(cx) {
            return;
        }
        // Commands of Git are about the repository on screen.
        self.show_repository(Id::Git(repo), w, cx);
        self.repositories.part = part;
        if self.repositories.shown != Some(repo) {
            return;
        }
        let general = match name.as_str() {
            "createBranch" => Some("git.branch"),
            "createTag" => Some("git.createTag"),
            "createWorktree" => Some("git.createWorktree"),
            _ => None,
        };
        if let Some(id) = general {
            return self.git_command(id, w, cx);
        }
        let Some(item) = item else { return };
        if self.is_checked_out(repo, &item)
            && matches!(name.as_str(), "checkout" | "deleteBranch" | "deleteTag")
        {
            return;
        }
        if let What::Tree(tree) = item.what {
            return self.act_on_worktree(&format!("git.{name}"), tree.path, w, cx);
        }
        if let ("compareRef", What::Ref(item)) = (name.as_str(), &item.what) {
            let end = ref_changes::End {
                commit: item.commit.clone(),
                name: item.name.clone(),
            };
            return self.free_flow(w, cx, async |flow| flow.compare_with_chosen(end).await);
        }
        self.git_flow(w, cx, async move |flow| flow.act_on(&name, item).await);
    }

    /// A worktree of the repository on screen.
    pub(in crate::workbench::source_control) fn act_on_worktree(
        &mut self,
        id: &str,
        path: PathBuf,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A worktree can't delete the folder that it is in.
        match self.repositories.shown_root() == Some(&*path) {
            true => self.worktree_row(id, path, w, cx),
            false => self.worktree_command(id, Some(path), w, cx),
        }
    }
}
