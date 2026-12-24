# Several repositories

A window can hold several repositories. Source Control lists them above the changes, with the branch of each one and how far it is from its remote. Click a repository to see its changes, or move with the arrow keys and press Enter. Click a branch to check out another one, or the arrows beside it to sync. Each repository keeps its own commit message.

An extension can add repositories of its own.

## Which repositories open

The window finds repositories in its folders and one level below them. The submodules of a repository open too and stand below it in the list. A file that you open from somewhere else brings its repository along.

Three kinds of repositories wait for you:

- **Around the folder.** If you open a folder inside a repository, a note asks whether to open that repository. **Always** and **Never** remember the answer for all folders.
- **From another place.** A repository that is in none of the folders opens after you trust it.
- **Of somebody else.** Git does not read a folder that belongs to another user. **Git: Manage Unsafe Repositories** lets you choose one that is safe. This adds the folder to `safe.directory` in your global Git configuration.

| Setting | Default | What it does |
| --- | --- | --- |
| `git.autoRepositoryDetection` | `true` | Where to look besides the folders themselves: below them (`subFolders`), beside open files (`openEditors`), both (`true`) or neither (`false`) |
| `git.repositoryScanMaxDepth` | `1` | How many folders deep to look. `-1` has no limit. |
| `git.repositoryScanIgnoredFolders` | `["node_modules"]` | Names of folders to leave out |
| `git.scanRepositories` | `[]` | More folders with repositories, as paths from the folder of the window |
| `git.ignoredRepositories` | `[]` | Repositories that never open, as full paths or paths from a folder of the window |
| `git.detectSubmodules` | `true` | Opens submodules too |
| `git.detectSubmodulesLimit` | `10` | How many of them open for each repository |
| `git.detectWorktrees` | `false` | Opens the other worktrees of a repository too |
| `git.detectWorktreesLimit` | `50` | How many of them open for each repository |
| `git.openRepositoryInParentFolders` | `prompt` | What to do with a repository around the folder: `prompt`, `always` or `never` |

A submodule or a worktree above the limit opens when you open one of its files.

## Open and close repositories

Right-click a repository and choose **Close Repository** or **Close Other Repositories**. It stays closed in this window, also after a restart. The files on the disk stay as they are.

| Command | What it does |
| --- | --- |
| **Git: Open Repository** | Opens the repository of a folder that you choose |
| **Git: Close Repository** | Closes one |
| **Git: Close Other Repositories** | Closes all but one |
| **Git: Reopen Closed Repositories…** | Opens one of the closed repositories again, or all of them |
| **Git: Open Repositories In Parent Folders** | Opens a repository around the folder |
| **Git: Manage Unsafe Repositories** | Opens a repository that belongs to another user |

The menu of a worktree can also open it as a folder, or delete it.

## Branches, stashes, tags and worktrees

Turn on `scm.repositories.explorer` to open each repository in the list. Below it stand its **Branches**, **Stashes**, **Tags** and **Worktrees**. A ring marks the branch that is checked out. Names with slashes, such as `work/one`, are in folders.

Click the arrow beside a name to open it, or double-click the name. With the keyboard, use Left and Right, or Enter. The window remembers which rows are open.

Rest the mouse on a row to see its button:

| Row | Button | Also in the menu |
| --- | --- | --- |
| **Branches**, **Tags**, **Worktrees** | Makes a new one | |
| **Stashes** | Puts changes aside | |
| A branch | Checks it out | Merge, rebase, create a branch from it, delete, compare with another branch or tag, copy its name or commit |
| A tag | Checks it out | Delete, compare with another branch or tag, copy its name or commit |
| A stash | Applies it | View, pop, drop, copy its name or branch |
| A worktree | Opens it in a new window | Open, delete, copy its path, branch or commit |

Click a stash to look into it.

## The active repository

Source Control and the status bar show the repository of the file in the editor. Open a file of another repository, and it takes over. A click in the list shows another one until you go to another file. A repository of an extension stays until you choose another one.

To keep one repository, give `scm.setActiveProvider` a shortcut in `keybindings.json` and choose the repository from its list. A pin marks it. Choose **Auto** in the same list to follow the editor again.

```json
[{ "key": "ctrl+alt+r", "command": "scm.setActiveProvider" }]
```

## Order and size

Open the **…** menu above the list and choose **View & Sort**, then **Repositories**, to sort by discovery time, name or path. Discovery time is the order in which the window found them. The window remembers your choice.

Right-click a repository to open a terminal in its folder.

| Setting | Default | What it does |
| --- | --- | --- |
| `scm.repositories.sortOrder` | `discovery time` | Order until you choose one in the menu: `discovery time`, `name` or `path` |
| `scm.repositories.visible` | `10` | Rows before the list scrolls. `0` shows all of them. |
| `scm.repositories.explorer` | `false` | Shows branches, stashes, tags and worktrees below each repository |
| `scm.alwaysShowRepositories` | `false` | Shows the list even if there is only one repository |
| `scm.providerCountBadge` | `hidden` | Shows the number of changes beside each repository: `auto` if there are any, `visible` always |
| `terminal.sourceControlRepositoriesKind` | `integrated` | Which terminal the menu of a repository offers: `integrated`, `external` or `both` |

**Source Control: Focus on Repositories View** goes to the list. If there is only one repository, the list appears for as long as the window is open.

While Source Control is open, the window looks at the other repositories every 20 seconds. If that takes long, it waits longer.
