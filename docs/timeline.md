# Timeline actions

Open Explorer and select a file. Click the **Timeline** header to open the view. It lists the commits of the file, its [local history](local-history.md) and rows of extensions. Commits need a trusted workspace. While you use it, the header can show extension buttons beside Pin and Refresh. Use **More Timeline Actions** (…) for additional commands. Hover over an extension entry to reveal its inline actions or right-click for its context menu. An entry can have menu actions even when clicking the entry itself does nothing.

Use ⌘-click on macOS or Ctrl-click on Windows to toggle individual rows without opening them. Shift-click to extend a range from the last anchor. Press F3 to [find a row](lists.md#find-a-name-in-a-tree) by its title. **View: Focus on Timeline** also supports Shift with the arrow keys, Home and End. Commands on a row outside the selection apply to that row alone. With two rows, **Compare Selected** in the context menu or **Timeline: Compare Selected** shows the older one on the left. Rows of extensions need a resource for this.

## Choose the sources

**Filter Timeline** in the header lists the sources of the file: **Git History**, **Local History** and those of extensions. Choose one to hide its rows, and choose it again to bring them back. All windows of the profile share the choice.

Some extensions have a history of the whole workspace. Choose **Pin Workspace Timeline** in the **…** menu of the header to see it. The pin in the header goes back to the active file.

Each source loads some rows at a time. A row waits until every source has loaded back to its time, so new rows never appear between the ones that you see. The next rows come when you scroll to the end, or with **Load more** if `timeline.pageOnScroll` is off.

**Timeline** follows the active editor. To keep the history of one file, right-click the file and choose **Open Timeline**, or click the pin in the header. **Timeline: Show Workspace** shows what extensions tell about the whole folder, and **Timeline: Show Active File** goes back.

The view asks for 50 rows at a time. `timeline.pageSize` changes that. It shows up to 2,000 rows of each source. Commits before a new name of the file are there too, if Git recognizes it.

## See who changed a line

In a trusted folder, the status bar shows who changed the line of the cursor and when. Click it, or run **Git: View Commit for Current Line**, to see the commit. A line that you changed says **Not Committed Yet**.

**Git: Toggle Git Blame Editor Decoration** shows the same behind the line. **Git: Toggle Git Blame Status Bar Item** turns the one in the status bar off.

| Setting | What it does |
| --- | --- |
| `git.blame.ignoreWhitespace` | `true` leaves out changes of spaces |
| `git.blame.statusBarItem.template`, `git.blame.editorDecoration.template` | The text. It can have `${authorName}`, `${authorEmail}`, `${authorDate}`, `${authorDateAgo}`, `${subject}`, `${hash}` and `${hashShort}` |
| `git.commitShortHashLength` | The length of `${hashShort}` |

In a very large file, some lines can have no author.

## See a whole commit

Click a commit to see what it changed in this file. The button at the end of its row, or **Open Commit** in its menu, shows all files of the commit in one tab and starts at this one.

Rest the mouse on a commit to see [its card](graph.md#the-card-of-a-commit) with the whole message.

## Rows of Git

**Staged Changes** stands for what is staged of the file. **Uncommitted Changes** stands for the rest, if `git.timeline.showUncommitted` is on. Click one to compare it, like in Source Control.

Right-click a row of Git for these actions:

| Action | What it does |
| --- | --- |
| **Open Changes** | Compares the file with the version before |
| **Open Commit** | Shows all files of the commit in one tab |
| **Select for Compare** | Remembers this version |
| **Compare with Selected** | Shows the remembered version on the left and this one on the right |
| **Copy Commit Hash**, **Copy Commit Message** | Copies it |

| Setting | Default | What it does |
| --- | --- | --- |
| `git.timeline.date` | `committed` | `committed` sorts by the time of the commit, `authored` by the time when somebody wrote it first. They differ after a rebase, for example. |
| `git.timeline.showAuthor` | `true` | Shows who made a commit, if the side bar is wide enough |
| `git.timeline.showUncommitted` | `false` | Shows changes that are not staged |

## Extension contributions

Declare commands in `contributes.commands` and add them to `contributes.menus`. The [test extension](../host/test/timeline-menus-fixture/package.json) demonstrates both menus, nested commands, enablement and product icons.

| Menu | Primary group | Command arguments |
| --- | --- | --- |
| `timeline/title` | `navigation` | The displayed file URI or `undefined` for workspace history |
| `timeline/item/context` | `inline` | The clicked `TimelineItem`, displayed URI or `undefined`, provider ID, and a selection array or `undefined` |

The fourth argument contains only entries from the clicked provider when the target belongs to a multiple selection. The provider receives its original API objects. Other extensions receive read-only copies without commands or private fields. Built-in Git commits keep their native open action and do not expose Git objects to extensions.

Use `view == timeline` and `timelineItem` to target an entry’s `contextValue`. The host evaluates `timelineForWorkspace`, `timelineFollowActiveEditor`, `timelineFocused`, `listMultiSelection`, `listDoubleSelection` and `timelineCanCompareSelection` for the current menu. The last key requires two selected entries with resource URIs. Each entry outside the selection gets single-item conditions. Command enablement and visibility are checked again after activation.

Use a product icon such as `$(history)` for a primary button. Commands without a usable icon and entries that do not fit remain available in the title overflow or the row’s context menu.
