# The graph of commits

Below the changes, Source Control shows the commits of the repository as a graph. Lines lead from each commit to the ones it comes from. The current commit has a ring instead of a dot, and merges have a ring around their dot.

Colored badges name branches. Blue is the current branch, purple its remote branch, and orange the usual branch of the remote if that is another one. Rest the mouse on a commit to see its author, time, message and all of its names.

Two more rows can appear. **Incoming Changes** stands for commits that only the remote branch has, **Outgoing Changes** for commits that you haven't pushed. Fetch to see what is new on the remote.

## Look into a commit

Click a commit to see its files, and a file to compare it with the version before. A merge is compared with its first parent. The rows for incoming and outgoing changes show all of their files together.

Rest the mouse on a commit and click the button at the end of its row to see all of its files in one tab. The rows for incoming and outgoing changes have this button too, and **Open Changes** in the menu does the same. **Open File** in the header of a file shows it as it is in that commit.

The arrow keys work too. Right and Left open and close a commit, Enter opens a comparison, and typing jumps to a message. Right-click a commit to copy its ID or its message.

Choose **View as List** or **View as Tree** in the **…** menu of the graph to show files with or without their folders.

## Choose branches

The graph starts from the current branch, its remote branch and the usual one. Click **Auto** above the graph to choose others. Press Space to check branches and tags, then Enter. **All** shows everything.

Two more buttons are for the current branch: one pulls, the other pushes or publishes it. If the side bar is narrow, they are in the **…** menu.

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
