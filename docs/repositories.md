# Several repositories

A window can hold several repositories. Source Control lists them at the top, with the branch of each one and how far it is from its remote. Click a branch to check out another one, or the arrows beside it to sync.

Below the list are the changes of all repositories. Each repository has its own field for a message and its own button. An extension can add repositories of its own.

## Choose which changes you see

At first you see the changes of every repository. Click one in the list to see only that one.

| In the list | What it does |
| --- | --- |
| Click, or Enter | Shows only this repository |
| Ctrl+click, or Ctrl+Shift+Enter | Adds this one, or takes it away |
| Shift+click | Shows all from the last one that you clicked to this one |

On macOS, use Cmd instead of Ctrl. The window remembers your choice for its folder. A repository that opens later shows its changes too.

Click the name of a repository above its changes to close or open them. A button in the title of Source Control does this for all repositories.

The buttons at the end of that row are for this repository: **Commit**, **Refresh**, and a **…** menu with everything else that Git can do. If the list shows only one repository, they stand in the title of Source Control. In a narrow side bar, the first two are in the menu.

To see one repository at a time, set `scm.repositories.selectionMode` to `single`. **Select Single Repository** in the **…** menu does the same, under **View & Sort** and **Repositories**.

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

## Changes of submodules

A repository doesn't keep the files of its submodules, only the commit of each. So a submodule is one change in the repository around it when another commit is checked out in it, or when it has changes that aren't in a commit yet.

- Click the change to compare the two commits. `-dirty` after the second one says that the submodule has changes of its own.
- **Stage Changes** takes the commit that is checked out now. What isn't in a commit stays in the submodule.
- **Discard Changes** checks out the commit that the repository has for the submodule. Changes inside that aren't in a commit stay there. To discard those, use the list of the submodule itself.
- **Open File** shows the folder in Explorer.

The changes of a commit in the graph list submodules too. Turn on `git.ignoreSubmodules` to leave them out of the list of changes.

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

The list can also open each repository. Set `scm.repositories.selectionMode` to `single` and turn on `scm.repositories.explorer`. Below each one stand its **Branches**, **Stashes**, **Tags** and **Worktrees**. A ring marks the branch that is checked out. Names with slashes, such as `work/one`, are in folders.

Click the arrow beside a name to open it, or double-click the name. With the keyboard, use Left and Right, or Enter. The window remembers which rows are open.

Rest the mouse on a row to see its button:

| Row | Button | Also in the menu |
| --- | --- | --- |
| **Branches**, **Tags**, **Worktrees** | Makes a new one | |
| **Stashes** | Puts changes aside | |
| A branch | Checks it out | Check out its commit, merge, rebase, create a branch from it, delete, compare with another branch or tag, copy its name or commit |
| A tag | Checks it out | Check out its commit, delete, compare with another branch or tag, copy its name or commit |
| A stash | Applies it | View, pop, drop, copy its name or branch |
| A worktree | Opens it in a new window | Open, delete, copy its path, branch or commit |

Click a stash to look into it.

## The active repository

Commands, the status bar and the graph are about one repository, the active one. This is the repository of the file in the editor. Open a file of another repository, and that one takes over. A click on a repository, on one of its changes or into its field makes it the active one until you go to another file.

If you see one repository at a time, a repository of an extension stays until you choose another one.

To keep one repository, give `scm.setActiveProvider` a shortcut in `keybindings.json` and choose the repository from its list. A pin marks it. Choose **Auto** in the same list to follow the editor again.

```json
[{ "key": "ctrl+alt+r", "command": "scm.setActiveProvider" }]
```

## Order and size

Open the **…** menu above the list and choose **View & Sort**, then **Repositories**, to sort by discovery time, name or path. Discovery time is the order in which the window found them. The window remembers your choice.

Right-click a repository to open a terminal in its folder. Its **…** button has the same commands as the one in the title of Source Control.

| Setting | Default | What it does |
| --- | --- | --- |
| `scm.repositories.sortOrder` | `discovery time` | Order until you choose one in the menu: `discovery time`, `name` or `path` |
| `scm.repositories.visible` | `10` | Rows before the list scrolls. `0` shows all of them. |
| `scm.repositories.selectionMode` | `multiple` | How many repositories show their changes: `multiple` or `single` |
| `scm.repositories.explorer` | `false` | Shows branches, stashes, tags and worktrees below each repository. Needs the selection mode `single`. |
| `scm.alwaysShowRepositories` | `false` | Shows the list even if there is only one repository |
| `scm.providerCountBadge` | `hidden` | Shows the number of changes beside each repository: `auto` if there are any, `visible` always |
| `terminal.sourceControlRepositoriesKind` | `integrated` | Which terminal the menu of a repository offers: `integrated`, `external` or `both` |

**Source Control: Focus on Repositories View** goes to the list. If there is only one repository, the list appears for as long as the window is open.

While Source Control is open, the window looks at the other repositories every 4 seconds, or every 20 seconds if you see one at a time. If that takes long, it waits longer.
