//! What can be done with a commit of the graph, and with its names.
use super::*;
use crate::workbench::locale::NativeMenu;
use flow::{Flow, Step, Stop};
use ref_changes::End;

const CHECKOUT: &str = "git.graph.checkout";
const DETACH: &str = "git.graph.checkoutDetached";
const DELETE_BRANCH: &str = "git.graph.deleteBranch";
const DELETE_TAG: &str = "git.graph.deleteTag";
const PICK: &str = "git.graph.cherryPick";
const WITH_REMOTE: &str = "git.graph.compareWithRemote";
const WITH_BASE: &str = "git.graph.compareWithMergeBase";
const WITH_REF: &str = "git.graph.compareRef";
/// Elsewhere these two start at the current commit.
const BRANCH: &str = "git.branch";
const TAG: &str = "git.createTag";

/// The command with this name, if it is about a commit of the graph.
pub(super) fn known(id: &str) -> Option<&'static str> {
    let mut all = [
        CHECKOUT,
        DETACH,
        DELETE_BRANCH,
        DELETE_TAG,
        PICK,
        WITH_REMOTE,
        WITH_BASE,
        WITH_REF,
    ]
    .into_iter();
    all.find(|known| *known == id)
}

/// An entry of the menu, with the commit that it was opened for.
#[derive(Clone, Debug, PartialEq, gpui::Action)]
#[action(no_json)]
pub(in crate::workbench) struct OnCommit {
    id: &'static str,
    commit: Arc<str>,
    /// The ID of the branch or the tag that it is about.
    name: Option<String>,
}

/// Whether a command can be about such a name.
fn fits(id: &str, kind: RefKind) -> bool {
    match id {
        CHECKOUT => true,
        DELETE_BRANCH => matches!(kind, RefKind::Branch | RefKind::Remote),
        _ => kind == RefKind::Tag,
    }
}

#[cfg(feature = "smoke")]
impl OnCommit {
    pub fn new(id: &'static str, commit: &str) -> Self {
        Self {
            id,
            commit: commit.into(),
            name: None,
        }
    }
}

impl Workbench {
    pub(in crate::workbench) fn graph_menu(&self, node: &Node) -> NativeMenu {
        let menu = NativeMenu::new().menu("Open Changes", Box::new(Cmd(VIEW)));
        if !node.real() {
            return menu;
        }
        let on = |id, name: Option<&Ref>| {
            Box::new(OnCommit {
                id,
                commit: node.commit.id.clone(),
                name: name.map(|name| name.id.clone()),
            })
        };
        let names = |menu: NativeMenu, title: &'static str, id| {
            let names = node.names.iter().map(|(name, _)| name);
            let mut names = names.filter(|name| fits(id, name.kind)).peekable();
            if names.peek().is_none() {
                return menu;
            }
            let list = names.fold(NativeMenu::new(), |list, name| {
                list.name(name.name.clone(), on(id, Some(name)))
            });
            menu.submenu(title, list)
        };
        let refs = self.graph.refs();
        let menu = names(menu.separator(), "Checkout", CHECKOUT)
            .menu("Checkout (Detached)", on(DETACH, None))
            .separator()
            .menu("Create Branch...", on(BRANCH, None));
        let menu = names(menu, "Delete Branch", DELETE_BRANCH)
            .separator()
            .menu("Create Tag...", on(TAG, None));
        names(menu, "Delete Tag", DELETE_TAG)
            .separator()
            .menu("Cherry Pick", on(PICK, None))
            .separator()
            .menu_with_disabled(
                "Compare with Remote",
                refs.remote.is_none(),
                on(WITH_REMOTE, None),
            )
            .menu_with_disabled(
                "Compare with Merge Base",
                refs.base.is_none(),
                on(WITH_BASE, None),
            )
            .menu("Compare with...", on(WITH_REF, None))
            .separator()
            .menu("Copy Commit ID", Box::new(Cmd(COPY_ID)))
            .menu("Copy Commit Message", Box::new(Cmd(COPY_MESSAGE)))
    }

    pub(in crate::workbench) fn run_on_commit(
        &mut self,
        action: &OnCommit,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut commits = self.graph.commits.iter();
        let Some(commit) = commits.find(|commit| commit.id == action.commit).cloned() else {
            return;
        };
        let mut names = commit.refs.iter();
        let name = action.name.as_ref();
        let name = name.and_then(|id| names.find(|name| name.id == *id).cloned());
        self.act_on_commit(action.id, commit, name, w, cx);
    }

    pub(super) fn act_on_commit(
        &mut self,
        id: &'static str,
        commit: Commit,
        name: Option<Ref>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !matches!(id, WITH_REMOTE | WITH_BASE) && !self.enter_graph(w, cx) {
            return;
        }
        let refs = self.graph.refs();
        let other = match id {
            WITH_REMOTE => &refs.remote,
            WITH_BASE => &refs.base,
            WITH_REF => {
                let end = self.end_of(&commit);
                return self.free_flow(w, cx, async |flow| flow.compare_with_chosen(end).await);
            }
            _ => {
                return self.git_flow(w, cx, async move |flow| {
                    flow.act_on_commit(id, commit, name).await
                });
            }
        };
        if let (Some(other), Some(root)) = (other, self.graph.root.clone()) {
            let ends = [
                End {
                    commit: other.commit.clone(),
                    name: other.name.clone(),
                },
                self.end_of(&commit),
            ];
            self.compare_ends(root, ends, w, cx);
        }
    }

    /// A commit has the name of its first branch or tag, if it has one.
    fn end_of(&self, commit: &Commit) -> End {
        let mut nodes = self.graph.nodes.iter();
        let node = nodes.find(|node| node.commit.id == commit.id);
        let name = node.and_then(|node| node.names.first());
        End {
            commit: commit.id.to_string(),
            name: match name {
                Some((name, _)) => name.name.clone(),
                None => self.short_commit(&commit.id).to_owned(),
            },
        }
    }
}

impl Flow {
    async fn act_on_commit(&mut self, id: &'static str, commit: Commit, name: Option<Ref>) -> Step {
        let at = commit.id.to_string();
        match id {
            DETACH => {
                self.wrote_files = true;
                self.switch(at, &["--detach"]).await
            }
            BRANCH => self.new_branch(None, &at).await,
            TAG => self.create_tag(Some(at)).await,
            PICK => self.cherry_pick(Some(at)).await,
            _ => {
                let name = match name {
                    Some(name) => name,
                    None => self.one_of(id, commit.refs).await?,
                };
                self.act_on_name(id, name).await
            }
        }
    }

    /// A key doesn't say which name of a commit it is about.
    async fn one_of(&mut self, id: &str, mut names: Vec<Ref>) -> Step<Ref> {
        names.retain(|name| fits(id, name.kind));
        let (placeholder, none) = match id {
            CHECKOUT => (
                "Select a branch or tag to checkout",
                "This commit has no branch or tag.",
            ),
            DELETE_BRANCH => ("Select a branch to delete", "This commit has no branch."),
            _ => ("Select a tag to delete", "This commit has no tag."),
        };
        let row = match names.len() {
            0 => return Stop::info(none),
            1 => 0,
            _ => {
                let rows = names.iter().enumerate();
                let rows = rows.map(|(handle, name)| host::PickItem {
                    handle,
                    label: name.name.clone(),
                    ..Default::default()
                });
                self.choose(placeholder, rows.collect()).await?.0
            }
        };
        Ok(names.swap_remove(row))
    }

    async fn act_on_name(&mut self, id: &str, name: Ref) -> Step {
        match (id, name.kind) {
            (CHECKOUT, _) => self.checkout_name(name.name, name.kind).await,
            (DELETE_BRANCH, RefKind::Branch) => {
                if self.current()?.as_ref() == Some(&name.name) {
                    return Stop::info("The active branch cannot be deleted.");
                }
                self.delete_branch(Some(name.name)).await
            }
            (DELETE_BRANCH, _) => {
                let own = self.app(|app, _, _| app.graph.refs().remote.as_ref() == Some(&name))?;
                if own {
                    return Stop::info("The remote branch of the active branch cannot be deleted.");
                }
                let Some((remote, branch)) = name.name.split_once('/') else {
                    return Ok(());
                };
                let full = format!("refs/heads/{branch}");
                self.delete_on_remote("branch", remote, branch, full).await
            }
            _ => self.git(move |git| git.delete_tag(&name.name)).await,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_command_is_about_names_that_it_can_change() {
        use RefKind::*;
        let kinds = |id| [Branch, Remote, Tag].map(|kind| fits(id, kind));
        assert_eq!(kinds(CHECKOUT), [true; 3]);
        assert_eq!(kinds(DELETE_BRANCH), [true, true, false]);
        assert_eq!(kinds(DELETE_TAG), [false, false, true]);
        // Without a commit, these two are commands for the current one.
        assert!(known(BRANCH).is_none() && known(TAG).is_none());
    }
}
