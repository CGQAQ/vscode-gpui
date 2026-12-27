# The list of changes

Source Control shows every changed file. Click one to compare it, or move with the arrow keys and press Enter. Type the first letters of a name to jump to it, or press F3 to [find a part of a name](lists.md#find-a-name-in-a-tree). The file in the editor is selected in the list.

## List or tree

**View as Tree** shows files in their folders. A folder that holds nothing but another folder shares its row. **View as List** shows all files below each other. A button above the list goes from one to the other. Both are also in the **…** menu under **View & Sort**, and in the menu of a right click below the list.

There you also sort the files by path, by name or by status. Each window remembers its choice for its folder.

In a Git repository, each row has buttons to stage, unstage and discard. The [guide to commits](commits.md) explains them.

## All files of a group in one tab

**Open Changes**, **Open Staged Changes** and **Open Untracked Changes** show every file of a group in one tab, one below the other. They are the first button of a Git group, and in the Command Palette. A click with the middle mouse button on a file opens its group at that file. [Comparisons](comparisons.md) describes how to move in such a tab.

The header of each file has buttons to stage, unstage or discard it. The list follows the repository while you see it, also when another program or another tab changes a file. This goes on when the side bar shows another repository.

## Close and open groups

Click a folder or a group to close it. In a tree, right-click a group and choose **Collapse All** to close all its folders. Left and Right also close and open the selected row.

## The message

The field above the list grows with your message. These keys work in it:

| Key | What it does |
| --- | --- |
| Ctrl+Enter (⌘Enter on macOS) | Commits, or does what the extension does with the message |
| Up at the start of the text | Brings back the message before this one |
| Down at the end of the text | Goes on to the message after it |
| Alt+Up, Alt+Down | The same from anywhere in the text |
| Escape | Clears the message. Undo brings it back. |

A message that you did not commit is still there when you open the folder again.

## Settings

| Setting | Default | What it does |
| --- | --- | --- |
| `scm.defaultViewMode` | `list` | `tree` starts with folders, until you choose a view in the menu |
| `scm.defaultViewSortKey` | `path` | Order of a list until you choose one: `path`, `name` or `status` |
| `scm.compactFolders` | `true` | Joins folders that hold nothing but another folder |
| `scm.autoReveal` | `true` | Selects the file of the active editor in the list |
| `scm.alwaysShowActions` | `false` | Shows the buttons of every row, not only below the mouse and in the selected row |
| `scm.alwaysShowRepositories` | `false` | Shows the list of repositories even if there is only one |
| `scm.countBadge` | `all` | What the number on the icon counts: the changes of `all` repositories, of the `focused` one, or nothing with `off` |
| `scm.providerCountBadge` | `hidden` | Shows the number of changes beside each repository: `auto` if there are any, `visible` always |
| `scm.showActionButton` | `true` | Shows the button that commits |
| `scm.showInputActionButton` | `true` | Shows the button that extensions add to the field for the message |
| `scm.inputMinLineCount` | `1` | Lines that the field for the message has at least |
| `scm.inputMaxLineCount` | `10` | Lines that it grows to, up to 50 |
| `scm.inputFontFamily`, `scm.inputFontSize` | `default`, `13` | Font of the message |

## Commands

An extension or your own shortcuts can use these: `workbench.scm.action.focusNextInput` and `focusPreviousInput` go to the message, `focusNextResourceGroup` and `focusPreviousResourceGroup` go from group to group, `collapseAll` closes the folders of a group. `setListViewMode`, `setTreeViewMode` and `setSortKey.name`, `.path` or `.status` change the view. All of them start with `workbench.scm.action.`
