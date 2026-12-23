//! The submenus of the Source Control view for branches and remotes. They have
//! the order of VS Code.
use super::*;
use gpui_kit::component::native_menu::NativeMenu;

/// Commands in groups. The titles are those of the list of all commands.
const FIRST: &[&[&str]] = &[&[
    "git.pull",
    "git.push",
    "git.clone",
    "git.checkout",
    "git.fetch",
]];
const TRANSFER: &[&[&str]] = &[
    &["git.sync", "git.syncRebase"],
    &["git.pull", "git.pullRebase", "git.pullFrom"],
    &["git.push", "git.pushForce", "git.pushTo", "git.pushToForce"],
    &["git.fetch", "git.fetchPrune", "git.fetchAll"],
];
const BRANCH: &[&[&str]] = &[
    &["git.merge", "git.rebase"],
    &["git.branch", "git.branchFrom"],
    &[
        "git.renameBranch",
        "git.deleteBranch",
        "git.deleteRemoteBranch",
    ],
    &["git.publish"],
];
const REMOTE: &[&[&str]] = &[&["git.addRemote", "git.removeRemote"]];
const STASH: &[&[&str]] = &[
    &["git.stash", "git.stashIncludeUntracked", "git.stashStaged"],
    &["git.stashApplyLatest", "git.stashApply"],
    &["git.stashPopLatest", "git.stashPop"],
    &["git.stashDrop", "git.stashDropAll"],
    &["git.stashView"],
];
const TAGS: &[&[&str]] = &[
    &["git.createTag", "git.deleteTag", "git.deleteRemoteTag"],
    &["git.pushTags"],
];

const WORKTREES: &[&[&str]] = &[
    &["git.createWorktree", "git.deleteWorktree"],
    &["git.openWorktree", "git.openWorktreeInNewWindow"],
];
const LAST: &[&[&str]] = &[&["git.showOutput"]];

fn title(id: &str) -> Option<(&'static str, &'static str)> {
    let mut all = COMMANDS.iter();
    let (id, title, _) = all.find(|(other, ..)| *other == id)?;
    Some((id, title.strip_prefix("Git: ").unwrap_or(title)))
}

impl Workbench {
    fn git_menu(&self, groups: &[&[&str]]) -> NativeMenu {
        self.git_items(NativeMenu::new(), groups)
    }

    fn git_items(&self, mut menu: NativeMenu, groups: &[&[&str]]) -> NativeMenu {
        for (ix, group) in groups.iter().enumerate() {
            if ix > 0 {
                menu = menu.separator();
            }
            let fits = group.iter().filter(|id| self.git_command_listed(id));
            for (id, title) in fits.filter_map(|id| title(id)) {
                menu = menu.menu(title, Box::new(Cmd(id)));
            }
        }
        menu
    }

    pub(super) fn add_first_items(&self, menu: NativeMenu) -> NativeMenu {
        self.git_items(menu, FIRST).separator()
    }

    pub(super) fn add_branch_menus(&self, menu: NativeMenu) -> NativeMenu {
        menu.submenu("Pull, Push", self.git_menu(TRANSFER))
            .submenu("Branch", self.git_menu(BRANCH))
            .submenu("Remote", self.git_menu(REMOTE))
            .submenu("Stash", self.git_menu(STASH))
            .submenu("Tags", self.git_menu(TAGS))
            .submenu("Worktrees", self.git_menu(WORKTREES))
    }

    pub(super) fn add_last_items(&self, menu: NativeMenu) -> NativeMenu {
        self.git_items(menu.separator(), LAST)
    }
}

#[test]
fn every_row_is_a_command_with_a_title() {
    let menus = [
        FIRST, TRANSFER, BRANCH, REMOTE, STASH, TAGS, WORKTREES, LAST,
    ];
    for id in menus.into_iter().flatten().copied().flatten() {
        assert!(title(id).is_some(), "{id}");
    }
}
