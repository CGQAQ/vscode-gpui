# The graph of commits

Below the changes, Source Control shows the commits of the repository as a graph. Lines lead from each commit to the ones it comes from. The current commit has a ring instead of a dot, and merges have a ring around their dot.

Colored badges name branches. Blue is the current branch, purple its remote branch, and orange the usual branch of the remote if that is another one. Rest the mouse on a commit to see its card.

Two more rows can appear. **Incoming Changes** stands for commits that only the remote branch has, **Outgoing Changes** for commits that you haven't pushed. They are only there if the graph shows these branches. Fetch to see what is new on the remote.

## The card of a commit

The card shows who made a commit and when, its message, how many files and lines it changed, and all of its branches and tags. People that the message names with `Co-authored-by:` are below the author. Click a name to write a mail.

You can move the mouse into the card. Click the ID to see all files of the commit in one tab, or the button beside it to copy the whole ID. The message is shown as Markdown, and its links open in the browser.

An [extension that uses Git](git.md#extensions-that-use-git) can add a picture of the author, links in the message, and commands at the end of the card.

The same card shows in the [Timeline](timeline.md) of a file, and in the status bar for the commit that changed the line with the cursor.

## Look into a commit

Click a commit to see its files, and a file to compare it with the version before. A merge is compared with its first parent. The rows for incoming and outgoing changes show all of their files together.

Rest the mouse on a commit and click the button at the end of its row to see all of its files in one tab. **Open Changes** in its menu does the same. The rows for incoming and outgoing changes have this button too, but no menu. **Open File** in the header of a file shows it as it is in that commit. A file below its commit has the same button and menu entry.

The arrow keys work too. Right and Left open and close a commit, Enter opens a comparison, and typing jumps to a message. Press F3 to [find a commit](lists.md#find-a-name-in-a-tree) by a part of its message or by its author. Right-click a commit for what you can do with it.

## Work with a commit

| In the menu of a commit | What it does |
| --- | --- |
| **Checkout** | Lists the branches and tags of the commit and checks out the one that you choose. For a branch of a remote, this is the local branch that follows it, or a new one. |
| **Checkout (Detached)** | Checks out the commit itself |
| **Create Branch…** | Asks for a name and starts a branch at this commit |
| **Delete Branch** | Lists the branches of the commit and deletes one, here or on the remote |
| **Create Tag…** | Gives the commit a tag |
| **Delete Tag** | Lists its tags and deletes one |
| **Cherry Pick** | Applies the commit to the current branch |
| **Copy Commit Hash**, **Copy Commit Message** | Copies it |

**Checkout**, **Delete Branch** and **Delete Tag** are only there if the commit has such a name. The current branch and its remote branch can't be deleted here.

## Compare branches and commits

The same menu compares a commit in one tab with all files that differ:

- **Compare with Remote** takes the remote branch of the current branch.
- **Compare with Merge Base** takes the branch that the current one comes from, the orange one.
- **Compare with…** lets you choose a branch or a tag.

The tab lists what the commit has changed since it left the other branch. The left side shows a file as it is in the other branch now. If there are no such changes, a message says so.

Choose **View as List** or **View as Tree** in the **…** menu of the graph to show files with or without their folders.

## Choose branches

The graph starts from the current branch, its remote branch and the usual one. Click **Auto** above the graph to choose others. Press Space to check branches and tags, then Enter. **All** shows everything.

With several repositories, the graph shows the active one. Click its name above the graph to choose another one that stays. **Auto** goes back to the active one. This works while Source Control shows [several repositories](repositories.md) together.

Three more buttons are for the remotes. The first one fetches from all of them. The other two pull the current branch, and push or publish it. If the side bar is narrow, they are in the **…** menu.

The target button goes to the current commit, and the button beside it reads the graph again. If branches move while you read further down, the graph stays where it is and says **Outdated**.

Click the title to close the graph, or drag its upper edge to change its height. The window remembers all of this for its folder. You can also drag the title to [another place](window.md#move-views-to-another-place), for example to the panel.

## Settings

| Setting | Default | What it does |
| --- | --- | --- |
| `scm.graph.pageSize` | `50` | How many commits load at a time, up to 1000 |
| `scm.graph.pageOnScroll` | `true` | Loads more commits when you scroll to the end. With `false`, click **Load More...** |
| `scm.graph.badges` | `filter` | `filter` names only the branches that the graph starts from, `all` shows other branches and tags too |
| `scm.graph.showIncomingChanges` | `true` | Shows the row for incoming changes |
| `scm.graph.showOutgoingChanges` | `true` | Shows the row for outgoing changes |

`scm.defaultViewMode` and `scm.compactFolders` count for the files of a commit too. The [guide to the list of changes](changes.md) describes them.

Themes and `workbench.colorCustomizations` can change the colors: `scmGraph.foreground1` to `scmGraph.foreground5` for the lines, `scmGraph.historyItemRefColor`, `scmGraph.historyItemRemoteRefColor` and `scmGraph.historyItemBaseRefColor` for the three branches.
