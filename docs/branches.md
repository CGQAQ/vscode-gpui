# Branches, remotes and stashes in Git

The commands on this page are in the Command Palette and start with **Git:**. Most of them are also in the **…** menu of Source Control. They act on the repository that Source Control shows.

## Branches

Click the branch in the status bar, or run **Checkout to…**. The list has the branches, those of the remotes, and the tags. Type to find one. If nothing has that name, press **Enter** to create a branch.

Choose a branch of a remote to get a local one that follows it. **Checkout detached…** goes to a commit without a branch.

If a checkout would overwrite your changes, a question offers three ways:

- **Stash & Checkout** puts the changes into a stash and leaves them there.
- **Migrate Changes** takes them along.
- **Force Checkout** discards them.

| Command | What it does |
| --- | --- |
| **Create Branch…** | Starts a branch at the current commit |
| **Create Branch From…** | Starts it at another branch or at a tag |
| **Rename Branch…** | Gives the current branch a new name |
| **Delete Branch…** | Deletes a local branch. A question comes first if its commits are in no other branch. |
| **Delete Remote Branch…** | Deletes a branch of a remote, after a question |
| **Merge…** | Brings another branch into the current one |
| **Rebase Branch…** | Puts your commits on top of another branch |
| **Cherry Pick…** | Brings one commit into the current branch. Give its ID. |

If there are conflicts, the files are under **Merge Changes**. Resolve them and commit, or go back with **Abort Merge**, **Abort Rebase** or **Abort Cherry Pick**. Going back also discards what you have changed since then.

## Pull and push

| Command | What it does |
| --- | --- |
| **Fetch** | Reads what is new on the remote. If there are several remotes, choose one. |
| **Fetch (Prune)** | Also forgets branches that the remote does not have any more |
| **Fetch From All Remotes** | Reads what is new on each remote |
| **Pull**, **Pull (Rebase)** | Brings new commits into the current branch |
| **Pull from…** | Does the same with another branch of a remote |
| **Push** | Sends your commits to the remote. If the branch is new, a question offers to publish it. |
| **Push to…** | Sends the current branch to the remote that you choose |
| **Sync**, **Sync (Rebase)** | Pulls, and then pushes |
| **Publish Branch…** | Creates the branch on a remote and follows it |
| **Add Remote…**, **Remove Remote** | Changes the list of remotes |

The picture in the status bar turns while commits come and go, or while another branch is checked out. With `git.supportCancellation`, a **Cancel** button in the status bar can stop the first half of a sync, which brings commits from the remote. Git may leave a merge half done then, so look at your repository afterwards.

The remotes, the login and the hooks are those of Git on your computer. If Git needs a password, [the window asks for it](git.md#names-and-passwords).

**Push (Force)** and **Push to… (Force)** replace commits of the remote. They are only there with `git.allowForcePush`, and ask before they start. Usually Git refuses if somebody else has pushed since your last fetch.

### What is new

The status bar shows the current branch. A `*` after its name means that files have changed, a `+` that something is staged, and a `!` that a merge or another step waits for you.

Beside it, `1↓ 2↑` means that the remote has one commit that you do not have, and that you have two that it does not have. Click it to sync. A cloud means that the branch is not on the remote yet. Click it to publish the branch.

If there is nothing to commit, the button below the message does the same: it says **Sync Changes** or **Publish Branch**. Choose the buttons that you want with `git.showActionButton`.

The numbers come from your last fetch. With `git.autofetch` the editor fetches by itself while a window is in use. It never asks for a password. If the remote wants a login that Git does not have, it stops for that repository. Turn the setting off and on again, or restart the editor, to try again.

## Protected branches

Name branches in `git.branchProtection` that nobody should commit to by mistake:

```json
"git.branchProtection": ["main", "release/*"]
```

These branches have a lock in the status bar and in the list of **Checkout to…**. Before a commit to one of them, a question offers to create a new branch for it. `git.branchProtectionPrompt` can do that without the question.

This only helps on your computer. It does not change the rules of the remote.

## Tags

**Create Tag…** asks for a name and a message for the current commit. **Push Tags** sends all tags. **Push (Follow Tags)** sends commits together with the tags that have a message. **Delete Tag…** deletes a tag here, and **Delete Remote Tag…** deletes it on a remote after a question.

If a pull brings another tag with the name of one of yours, a question offers to replace it.

## Stashes

A stash keeps changes for later and takes them out of your files.

| Command | What it does |
| --- | --- |
| **Stash** | Keeps the changes of files that Git knows |
| **Stash (Include Untracked)** | Keeps new files as well |
| **Stash Staged** | Keeps only what is staged. This needs Git 2.35. |
| **Apply Stash…**, **Apply Latest Stash** | Brings the changes back and keeps the stash |
| **Pop Stash…**, **Pop Latest Stash** | Brings them back and deletes the stash |
| **View Stash…** | Shows all files of a stash in one tab, compared with the commit before it. New files are there too. |
| **Drop Stash…**, **Drop All Stashes…** | Deletes stashes, after a question |

The tab of a stash has buttons that apply or drop the stash. The menu at the end of the tabs can pop it too. The tab closes when the stash is applied or dropped.

You can give each stash a message. If there are conflicts, the stash stays.

## Settings for branches

| Setting | Default | What it does |
| --- | --- | --- |
| `git.checkoutType` | `["local", "remote", "tags"]` | What **Checkout to…** lists, in this order |
| `git.branchSortOrder` | `committerdate` | Newest commits first, or by name with `alphabetically` |
| `git.showReferenceDetails` | `true` | Shows the author, the time and the message of the last commit |
| `git.commitShortHashLength` | `7` | How many characters of the ID of a commit are shown in these lists |
| `git.branchProtection` | `[]` | Branches to protect. Names can have wildcards. `!main` means every branch but `main`. |
| `git.branchProtectionPrompt` | `alwaysPrompt` | Asks, commits anyway with `alwaysCommit`, or commits to a new branch with `alwaysCommitToNewBranch` |
| `git.pullBeforeCheckout` | `false` | Brings a branch without commits of its own up to date first |
| `git.branchPrefix` | | What the names of new branches start with |
| `git.branchWhitespaceChar` | `-` | What replaces spaces in a name |
| `git.branchValidationRegex` | | A regular expression that new names have to match |
| `git.branchRandomName.enable` | `false` | Proposes a random name |
| `git.branchRandomName.dictionary` | `["adjectives", "animals"]` | The lists for it. There are also `colors` and `numbers`. |

## Settings for pull and push

| Setting | Default | What it does |
| --- | --- | --- |
| `git.autofetch` | `false` | Fetches from time to time. With `all` it fetches from each remote. Pauses on a [metered connection](extensions.md#save-data-on-a-metered-connection). |
| `git.autofetchPeriod` | `180` | Seconds between two of these fetches |
| `git.enableStatusBarSync` | `true` | Shows in the status bar what there is to pull and push |
| `git.showActionButton` | all `true` | Which of the buttons `commit`, `publish` and `sync` are below the message |
| `git.pruneOnFetch` | `false` | Each fetch works like **Fetch (Prune)** |
| `git.fetchOnPull` | `false` | A pull fetches all branches first |
| `git.pullTags` | `true` | A pull fetches all tags |
| `git.replaceTagsWhenPull` | `false` | Replaces your tags without the question |
| `git.autoStash` | `false` | Puts changes aside before a pull and brings them back |
| `git.ignoreRebaseWarning` | `false` | Does not ask if a branch seems to have been rebased |
| `git.rebaseWhenSync` | `false` | A sync rebases your commits |
| `git.supportCancellation` | `false` | Shows a button that stops a sync before it pushes |
| `git.followTagsWhenSync` | `false` | A sync pushes tags that have a message |
| `git.showPushSuccessNotification` | `false` | Tells you when a push is done |
| `git.allowForcePush` | `false` | Allows pushes that replace commits |
| `git.confirmForcePush` | `true` | Asks before each of them |
| `git.useForcePushWithLease` | `true` | Refuses if the remote has changed since the last fetch |
| `git.useForcePushIfIncludes` | `true` | Also refuses if you have fetched commits but never had them in your branch |

## Settings for stashes

| Setting | Default | What it does |
| --- | --- | --- |
| `git.promptToSaveFilesBeforeStash` | `always` | Which files with unsaved changes to ask about: all, only `staged` ones, or none with `never` |
| `git.useCommitInputAsStashMessage` | `false` | Proposes the message of the next commit |
