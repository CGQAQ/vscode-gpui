# Staging and committing in Git

Open Source Control with **Ctrl+Shift+G** (**⌃⇧G** on macOS). Write a message above the list and press **Ctrl+Enter** (**⌘Enter** on macOS) or click **Commit**. The commands below are in the Command Palette and start with **Git:**.

## Choose what to commit

| Button | What it does |
| --- | --- |
| **+** | Stages the changes, so that the next commit has them |
| **−** | Takes them out of the next commit. The file stays as it is. |
| Curved arrow | Discards the changes, after a question |

The buttons stand in each file, in each folder of a tree and in the title of each group. **Stage All Changes**, **Unstage All Changes** and **Discard All Changes** act on the whole repository.

Discarding cannot be undone. Untracked files go to the Recycle Bin or the Trash if there is one. With `git.discardUntrackedChangesToTrash` off, they are deleted.

To stage only some lines, select them in the editor and press **Ctrl+K Ctrl+Alt+S** (**⌘K ⌥⌘S**). **Ctrl+K Ctrl+N** (**⌘K ⌘N**) takes selected lines out again in the comparison of a staged file. **Ctrl+K Ctrl+R** (**⌘K ⌘R**) puts back the lines from before the change.

## Commit

If nothing is staged, a question offers to stage and commit all changes. Choose **Always** to never see it again, or **Never** to commit only what is staged. Before the commit, a question also names files that you have not saved.

The arrow beside **Commit** has three more ways:

- **Commit (Amend)** replaces the last commit.
- **Commit & Push** publishes the commit. If the branch is new, a question comes first.
- **Commit & Sync** pulls, and then pushes.

The palette also has commands to commit only what is staged or everything, to commit without changes, and to add your name with **Signed Off**. The ones with **No Verify** skip the hooks. They need `git.allowNoVerifyCommit`.

If you leave the message empty, it opens in an editor. See [below](#write-the-message-in-an-editor). A commit that fails keeps your message.

**Undo Last Commit** puts the message back into the field and keeps the changes staged.

If the repository has a commit template, it waits in the field. **Restore Commit Template** brings it back.

### Write the message in an editor

Commit without a message, and the file `COMMIT_EDITMSG` opens. Lines with `#` are only for you. Two lines at the side show where the subject and the other lines should end.

- **Commit** at the top of the editor saves the message and commits. Saving and closing the tab does the same.
- **Cancel** in the **…** menu of the editor makes no commit.

With `git.verboseCommit` the changes stand below the message. They do not become a part of it. With `git.useEditorAsCommitInput` turned off, a field at the top of the window asks for the message instead.

Turn on `git.terminalGitEditor` to get the same for `git commit` in a new terminal of the window. Other commands that need an editor, such as `git rebase -i`, use it too.

## Settings for the list

| Setting | Default | What it does |
| --- | --- | --- |
| `git.untrackedChanges` | `mixed` | Shows untracked files with the others, in a group of their own (`separate`) or not at all (`hidden`). Commands for all changes include them only with `mixed`. |
| `git.countBadge` | `all` | What counts for the number on the icon: `all`, only `tracked` files, or nothing with `off` |
| `git.openDiffOnClick` | `true` | A click on a change compares it. Otherwise it opens the file. |
| `git.mergeEditor` | `true` | A click on a file with conflicts opens the [merge editor](merging.md). Otherwise it opens the file. VS Code has this off at first. |
| `git.showInlineOpenFileAction` | `true` | Shows the button that opens the file |
| `git.alwaysShowStagedChangesResourceGroup` | `false` | Shows **Staged Changes** even if it is empty |
| `git.closeDiffOnOperation` | `false` | Closes the comparison of a file when you stage, unstage, discard or commit it. A tab with several files closes when that is done with all of them. |
| `git.discardUntrackedChangesToTrash` | `true` | Moves untracked files to the Recycle Bin or the Trash when you discard them |

## Settings for commits

| Setting | Default | What it does |
| --- | --- | --- |
| `git.enableSmartCommit` | `false` | Commits all changes if nothing is staged |
| `git.suggestSmartCommit` | `true` | Asks about that if it is off |
| `git.smartCommitChanges` | `all` | `tracked` leaves out untracked files |
| `git.promptToSaveFilesBeforeCommit` | `always` | Which files to ask about: all, only `staged` ones, or none with `never` |
| `git.postCommitCommand` | `none` | `push` or `sync` after each commit |
| `git.rememberPostCommitCommand` | `false` | Does the same after a commit as you chose for the last one |
| `git.confirmSync` | `true` | Asks before a sync |
| `git.enableCommitSigning` | `false` | Signs commits. Git needs a key for it. |
| `git.alwaysSignOff` | `false` | Adds a line with your name to each message |
| `git.requireGitUserConfig` | `true` | Does not let Git guess your name and email |
| `git.allowNoVerifyCommit` | `false` | Allows commits that skip the hooks |
| `git.confirmNoVerifyCommit` | `true` | Asks before each of them |
| `git.confirmEmptyCommits` | `true` | Asks before a commit without changes |
| `git.diagnosticsCommitHook.enabled` | `false` | Asks before committing files with problems |
| `git.diagnosticsCommitHook.sources` | `{ "*": "error" }` | The least severe problem that counts, for each source |

## Settings for the message

| Setting | Default | What it does |
| --- | --- | --- |
| `git.showCommitInput` | `true` | Shows the field for the message |
| `git.useEditorAsCommitInput` | `true` | Opens an editor if the message is empty |
| `git.verboseCommit` | `false` | Shows the changes below the message in that editor |
| `git.terminalGitEditor` | `false` | Opens the messages of Git in new terminals in an editor as well |
| `git.inputValidation` | `false` | Shows a note below a message with a line that is too long. Click **Hard wrap line** in it to break the line. |
| `git.inputValidationSubjectLength` | `50` | Length of the first line |
| `git.inputValidationLength` | `72` | Length of the other lines |
