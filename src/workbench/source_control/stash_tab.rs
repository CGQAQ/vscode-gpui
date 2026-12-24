//! What a tab with the files of a stash can do with that stash.
use super::*;
use diff::many::Page;
use flow::{Flow, Step, Stop};

const APPLY: &str = "git.stashApplyEditor";
const POP: &str = "git.stashPopEditor";
const DROP: &str = "git.stashDropEditor";
/// Commands with their titles, in the order of the menu.
pub(in crate::workbench) const COMMANDS: [(&str, &str); 3] = [
    (APPLY, "Apply Stash"),
    (POP, "Pop Stash"),
    (DROP, "Drop Stash"),
];
/// Those with a button, and their pictures.
pub(in crate::workbench) const BUTTONS: [(&str, &str, char); 2] = [
    (APPLY, "Apply Stash", '\u{ec27}'),
    (DROP, "Drop Stash", '\u{ea81}'),
];

pub(super) fn handles(id: &str) -> bool {
    COMMANDS.iter().any(|(known, _)| *known == id)
}

/// The commit of the stash that an address names.
fn stash_in(address: &str) -> Option<&str> {
    let parts = address.strip_prefix("git-stash:")?.rsplit('/').next()?;
    let (_, commit) = parts.split(',').next()?.split_once("..")?;
    Some(commit)
}

impl Page {
    pub(in crate::workbench) fn is_stash(&self) -> bool {
        stash_in(&self.address).is_some()
    }
}

impl Flow {
    async fn act_on_tab(&mut self, id: String, commit: String, tab: String) -> Step {
        let stashes = self.git(|git| git.stashes()).await?;
        let mut stashes = stashes.into_iter();
        let Some(stash) = stashes.find(|stash| stash.commit == commit) else {
            return Stop::info("This stash is not there any more.");
        };
        let close = |flow: &mut Self| {
            flow.app(|app, w, cx| {
                app.close_tabs(&[tab], false, w, cx);
            })
        };
        if id == DROP {
            self.drop_stash(Some(stash)).await?;
            return close(self);
        }
        close(self)?;
        self.unstash(stash, id == POP).await
    }
}

impl Workbench {
    /// Do it with the stash of a page, or of the one in the active editor.
    pub(in crate::workbench) fn stash_tab_command(
        &mut self,
        id: &str,
        page: Option<u64>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut tabs = self.tabs.iter();
        let tab = match page {
            Some(id) => tabs.find(|tab| matches!(tab, Tab::Changes(page) if page.id == id)),
            None => self.tabs.get(self.active),
        };
        let Some(tab @ Tab::Changes(page)) = tab else {
            return;
        };
        let (Some(commit), Some(origin)) = (stash_in(&page.address), &page.git) else {
            return;
        };
        let (commit, tab, id) = (commit.to_owned(), tab.tab_id(), id.to_owned());
        let mut all = self.repositories.all.iter();
        let Some(known) = all.find(|known| known.place.root == origin.root) else {
            return self.message("info", "The repository of this stash is not open.", cx);
        };
        let repo = known.id;
        if self.git_is_busy(cx) {
            return;
        }
        // Commands of Git are about the repository on screen.
        self.show_repository(repositories::Id::Git(repo), w, cx);
        if self.repositories.shown == Some(repo) {
            self.git_flow(w, cx, async move |flow| {
                flow.act_on_tab(id, commit, tab).await
            });
        }
    }
}

#[test]
fn the_address_of_a_tab_names_its_stash() {
    let one = "git-stash:/D:/a..b/repo/12..34";
    assert_eq!(stash_in(one), Some("34"));
    assert_eq!(stash_in(&format!("{one},..56")), Some("34"));
    assert_eq!(stash_in("scm-history-item:/repo/12..34"), None);
    assert!(
        BUTTONS
            .iter()
            .all(|(id, title, _)| COMMANDS.contains(&(id, title)))
    );
}
