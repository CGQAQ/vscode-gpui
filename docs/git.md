# Repositories, worktrees and files in Git

The commands on this page are in the Command Palette and start with **Git:**. For commits see the [guide to commits](commits.md), for branches the [guide to branches](branches.md).

## Start a repository

Open a folder that is not in Git and go to Source Control. **Initialize Repository** makes a repository of it. Its first branch is `main`. Choose another name with `git.defaultBranchName`.

**Git: Initialize Repository** does the same for one of several open folders, or for another folder that you choose. It offers to open that one afterwards.

## Clone a repository

Run **Git: Clone**, or click **Clone Repository** in a window without a folder. Give the address of the repository. You can also paste the whole line that starts with `git clone`. Then choose the folder to put it in. The clone gets a folder of its own there, with the name of the repository. If that is taken, it gets a number.

The status bar shows how far it is. Click the button beside it to stop. That removes what is there so far.

In the end a question offers to open the clone. `git.openAfterClone` does so without asking. **Git: Clone (Recursive)** also gets the submodules.

If you always use the same place, set `git.defaultCloneDirectory`. The list then starts with that folder.

If the server wants to know who you are, the window asks. See [names and passwords](#names-and-passwords).

## Names and passwords

Git first looks for a login that it knows, for example from a credential helper. If there is none, the window asks for the user name and the password at its top. It also asks for the passphrase of an SSH key, and whether to trust a new server. Compare the fingerprint before you choose **yes**. Escape stops the command.

Nobody sees a password that you type, and the editor does not keep it. It goes only to the Git that has asked. To type it once and for all, set up a credential helper.

Git in a terminal of the window asks for names and passwords in the same way. SSH asks in the terminal itself.

| Setting | Default | What it does |
| --- | --- | --- |
| `git.useIntegratedAskPass` | `true` | Asks in the window |
| `git.terminalAuthentication` | `true` | Does so for Git in new terminals too |

A fetch that starts by itself with `git.autofetch` never asks.

## Worktrees

A worktree is another folder with a checkout of the same repository. Use it to work on two branches at a time.

| Command | What it does |
| --- | --- |
| **Create Worktree…** | Checks out a branch, a tag or a new branch in another folder. It suggests one beside the repository. |
| **Open Worktree in Current Window**, **Open Worktree in New Window** | Opens one of the other worktrees |
| **Delete Worktree…** | Removes the folder of a worktree. A question comes first if it has changed or new files. |
| **Migrate Worktree Changes…** | Takes the changes of a worktree to the main folder |

A new worktree only has the files that Git knows. Two settings bring more to it, both with the patterns of a `.gitignore` file and both only for what Git ignores:

```json
"git.worktreeIncludeFiles": [".env", "config/*.local.json"],
"git.worktreeSymlinkFolders": ["node_modules/"]
```

- `git.worktreeIncludeFiles` copies files and folders. A file that is already there stays.
- `git.worktreeSymlinkFolders` shares folders through a link, so that nothing is copied. A change in one worktree is then in all of them. On Windows this works without administrator rights, but only for folders on a disk of the computer.

This also happens for worktrees that extensions make. If something can't be copied or shared, a message says how much and why, and the worktree stays. **Delete Worktree…** removes the links and leaves the shared folders alone.

A [task for new worktrees](tasks.md#tasks-for-a-new-worktree) can do the rest, such as installing packages.

A branch can only be in one worktree. If you choose one that is somewhere else already, a question offers to open that folder.

If Source Control shows a worktree, the menu of a changed file has **Compare with Workspace**. It shows the file of the main folder on the left and the one of the worktree on the right.

**Migrate Worktree Changes…** asks first, because the worktree loses its changes. If you have changed the same files in the main folder and not staged them, nothing happens and a message names them. If the changes don't fit, the main folder has conflicts and the worktree keeps its changes.

## Files

These commands are for the file in the editor.

| Command | What it does |
| --- | --- |
| **Open Changes** | Compares the file with its last version |
| **Open File** | Goes from the comparison to the file, at the same place |
| **Open File (HEAD)** | Shows the file as it is in the last commit |
| **Rename** | Renames or moves the file in Git. The new name starts from the folder of the repository. The new folder has to exist. |
| **Delete** | Deletes the file from the folder and from Git. It only does so if all of its changes are in a commit. |
| **Add to .gitignore** | Adds the file to the list of files that Git ignores |

**Open File (HEAD)** and **Add to .gitignore** are also in the menu of a row in Source Control.

And these are for all files:

| Command | What it does |
| --- | --- |
| **Open All Changes** | Opens every changed file |
| **Close All Diff Editors** | Closes the comparisons of Git |
| **Close All Unmodified Editors** | Closes files that have no changes in Git. Files with unsaved text stay open. |
| **Refresh** | Looks for changes now |
| **Show Git Output** | Opens the output. It has a line for each command that Git ran for you, with the time that it took, and what failed commands wrote. |

A file that you have moved or renamed is one row with the letter `R` once Git knows the new name. Its tooltip shows both names. Unstage it, and the old name comes back as well.

## Large repositories

Source Control shows up to 10,000 changes of a repository. If there are more, a message says so. When most of them are in a folder like `node_modules`, it offers to add that folder to `.gitignore`. Such a repository is not read again after each change of a file. Use **Refresh** for that.

## Extensions that use Git

Extensions work with Git here as they do in VS Code, if you trust the folder. They see the repositories of Source Control with their branches, remotes and changes. They can stage, commit, switch branches, fetch, pull and push, and they can write into the field for the message. What they do shows in the window right away.

An extension can also add something to the window:

- **A login.** If an extension knows the name and the password for a server, the window does not ask for them.
- **Places to clone from.** **Git: Clone** then has a list where you choose one or type an address.
- **A place to publish.** If your repository has no remote, **Publish Branch** lets the extension make one.
- **Commands after a commit.** They are at the end of the menu beside the **Commit** button.
- **Protected branches.** They have a lock and ask before a commit, like those in `git.branchProtection`.
- **More about a commit.** [The card of a commit](graph.md#the-card-of-a-commit) then has a picture of the author, links in the message, or more commands.
- **Help with a failed push**, for example a fork of a repository that you can't write to.

If you install another extension with the ID `vscode.git`, extensions use that one.

## Settings

| Setting | Default | What it does |
| --- | --- | --- |
| `git.enabled` | `true` | Uses Git at all. Extensions notice a change after you reload the window. |
| `git.path` | `null` | The Git program to use, as a full path. A list also works. The first file that exists counts. Only your user settings can choose it. |
| `git.autorefresh` | `true` | Looks for changes by itself |
| `git.decorations.enabled` | `true` | Shows the state of files with colors and letters in the [Explorer](explorer.md) and in other lists, and what Git ignores in gray |
| `git.defaultBranchName` | `main` | The first branch of a new repository. If it is empty, the configuration of Git decides. |
| `git.defaultCloneDirectory` | `null` | The folder that a clone offers first. `~` is your home folder. |
| `git.statusLimit` | `10000` | How many changes the list can have. `0` has no limit. |
| `git.ignoreLimitWarning` | `false` | Says nothing if there are more |
| `git.worktreeIncludeFiles` | `[]` | Ignored files that a [new worktree](#worktrees) gets as copies |
| `git.worktreeSymlinkFolders` | `[]` | Ignored folders that a new worktree shares |
| `git.ignoreSubmodules` | `false` | Leaves [submodules](repositories.md#changes-of-submodules) out of the changes of the repository around them |
| `git.similarityThreshold` | `50` | How much of a file has to stay the same, in percent, to be a renamed one |
| `git.optimisticUpdate` | `true` | Changes the list right after a command, before Git has read all files again |
| `git.showProgress` | `true` | Shows a moving line above the changes while Git works |
| `git.commandsToLog` | `[]` | Commands such as `pull` or `commit`. The output also has what these write when all goes well. |
| `git.openAfterClone` | `prompt` | Opens a clone in this window (`always`), in a new one (`alwaysNewWindow`), in this one if no folder is open (`whenNoFolderOpen`), or asks |
